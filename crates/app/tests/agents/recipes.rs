//! The recipes for agents are tests (AG-7, AG-8; docs/decisions/0100): each page of `docs/agent/recipes` runs here
//! against a running application, step by step, as an agent would run it — every `webcyclone ctl` call of the page
//! goes through the real binary and its socket, every file of the page is written where the page says — and every
//! answer must be the one the page shows. The files of the plugin of a recipe are a real folder,
//! `docs/agent/recipes/<name>/`, equal to the last version of each file on the page.
//!
//! What a page holds, for this test:
//!
//! - a block ```` ```sh ```` with one line `webcyclone ctl <method>` or `webcyclone ctl <method> --json '<object>'`,
//!   and right after it a block ```` ```json ```` with its answer — or `{"error": …}` as `ctl` prints a refusal;
//! - a block ```` ```<language> <path> ```` with a file: written into the folder of the plugin the last
//!   `plugins.create` of the page made, or into the project when the path starts with `<project>/`;
//! - `<!-- person: allow <plugin> -->`: the person allows what the plugin asks for, as in the window Plugins;
//! - `<!-- person: allow the compiler of Rust -->`: the person allows the download of the compiler of the ports of
//!   plugins, and it is installed. Here the toolchain of the tests, which `WEBCYCLONE_TEST_RUST_TOOLCHAIN` names, is
//!   put where WebCyclone installs its own; a page with this step without the variable is skipped, `SKIPPED` in its
//!   output (docs/decisions/0127, 0132).
//!
//! The ids of changes, times, durations, the memory of a plugin, the process and the directories differ from one run
//! to another: the page shows them as on the machine of a person (`/Users/me/…`, ids in the order they appear), and
//! the test compares durations, memory and times by their kind only. A method that reads is called again until its
//! answer is the one of the page (an agent waits the same way: a plugin is found within a second), one that acts once.
//!
//! `WEBCYCLONE_UPDATE_PLUGIN_API=1 cargo test -p webcyclone-app --test window agents::recipes::` writes the answers
//! into the pages and the files into the folders instead of checking them.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use webcyclone_app::agent_changes;
use webcyclone_control_api::{errors, reference::sorted, table};
use webcyclone_core::{Paths, api::errors::ApiError};

use crate::agents::{
    control_calls::{self, Face},
    support::{Profile, Running},
};

/// Every recipe: a test that runs it, the name of its page and what the test checks besides. A page of the folder
/// without its line here fails `ag7_ag8_every_page_of_recipes_runs`.
macro_rules! recipes {
    ($($test:ident: $name:literal $(=> $check:expr)?,)*) => {
        const RECIPES: &[&str] = &[$($name),*];
        $(
            #[test]
            fn $test() {
                let Some(_run) = recipe($name) else {
                    return;
                };
                $(($check)(&_run);)?
            }
        )*
    };
}

/// Where the pages are, from the root of the repository.
const FOLDER: &str = "docs/agent/recipes";

/// How the pages show the directories of the run.
const SHOWN_SETTINGS: &str = "/Users/me/Library/Application Support/webcyclone";
const SHOWN_PROJECT: &str = "/Users/me/projects/shop";
const SHOWN_PID: u64 = 4242;
/// The first time a page shows; the next ones follow it by a second each, in their order.
const SHOWN_TIME: (u32, u32, u32) = (10, 0, 0);

/// Values of these fields are measured, not decided: compared by their kind. `reloads` counts the loads of a plugin
/// again, one or two after `changes.commit` and `plugins.reload`: the look of the watcher of the folder after the
/// commit may come before the reload or after it (docs/decisions/0102).
const MEASURED: [&str; 8] = [
    "bytes",
    "milliseconds",
    "total_microseconds",
    "worst_microseconds",
    "code_microseconds",
    "busiest_code_microseconds",
    "memory_bytes",
    "reloads",
];

/// How long a method that reads may take to give the answer of the page.
const PATIENCE: Duration = Duration::from_secs(30);

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .to_owned()
}

fn is_update() -> bool {
    std::env::var_os("WEBCYCLONE_UPDATE_PLUGIN_API").is_some_and(|value| value == "1")
}

/// A fenced block of a page: its info string, and where its text is in the page.
#[derive(Clone, Debug)]
struct Block {
    info: String,
    /// Bytes of the text between the fences.
    range: std::ops::Range<usize>,
    /// The line of the opening fence, from one.
    line: usize,
}

#[derive(Clone, Debug)]
enum Step {
    Call {
        method: String,
        params: Value,
        answer: Block,
        line: usize,
    },
    File {
        path: String,
        text: String,
        line: usize,
    },
    PersonAllows {
        plugin: String,
    },
    PersonAllowsTheCompiler,
}

/// The step of a page where the person allows the compiler of Rust.
const ALLOW_THE_COMPILER: &str = "person: allow the compiler of Rust";

/// The variable that names the root of a toolchain of Rust for the tests (docs/decisions/0127).
const TOOLCHAIN: &str = "WEBCYCLONE_TEST_RUST_TOOLCHAIN";

/// The blocks and the comments of a page in their order.
enum Part {
    Block(Block),
    Comment(String),
}

fn parts(page: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut offset = 0;
    let mut open: Option<(String, usize, usize)> = None;
    for (number, line) in page.split_inclusive('\n').enumerate() {
        let trimmed = line.trim_end_matches('\n');
        match &open {
            None if trimmed.starts_with("```") => {
                open = Some((
                    trimmed[3..].trim().to_owned(),
                    offset + line.len(),
                    number + 1,
                ));
            }
            None if trimmed.starts_with("<!--") && trimmed.ends_with("-->") => {
                let comment = trimmed.trim_start_matches("<!--").trim_end_matches("-->");
                parts.push(Part::Comment(comment.trim().to_owned()));
            }
            Some((info, start, opened)) if trimmed == "```" => {
                parts.push(Part::Block(Block {
                    info: info.clone(),
                    range: *start..offset,
                    line: *opened,
                }));
                open = None;
            }
            _ => {}
        }
        offset += line.len();
    }
    assert!(open.is_none(), "a block is not closed");
    parts
}

/// The words of a line of `sh` with single quotes, as the shell splits them.
fn words(line: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => word.push(c),
                        None => return Err("a quote is not closed".into()),
                    }
                }
            }
            c if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            '"' | '\\' | '$' | '`' => {
                return Err(format!("`{c}`: only single quotes are read here"));
            }
            c => {
                word.push(c);
                in_word = true;
            }
        }
    }
    if in_word {
        words.push(word);
    }
    Ok(words)
}

fn steps(name: &str, page: &str) -> Vec<Step> {
    let mut steps = Vec::new();
    let parts = parts(page);
    let mut iter = parts.into_iter().peekable();
    while let Some(part) = iter.next() {
        match part {
            Part::Comment(comment) => {
                if comment == ALLOW_THE_COMPILER {
                    steps.push(Step::PersonAllowsTheCompiler);
                } else if let Some(plugin) = comment.strip_prefix("person: allow ") {
                    steps.push(Step::PersonAllows {
                        plugin: plugin.trim().to_owned(),
                    });
                }
            }
            Part::Block(block) => {
                let text = &page[block.range.clone()];
                let info: Vec<&str> = block.info.split_whitespace().collect();
                match info.as_slice() {
                    ["sh"] => {
                        let lines: Vec<&str> = text
                            .lines()
                            .filter(|line| !line.trim().is_empty())
                            .collect();
                        let [line] = lines.as_slice() else {
                            panic!(
                                "{name}.md:{}: one call of `webcyclone ctl` per block",
                                block.line
                            )
                        };
                        let words = words(line).unwrap_or_else(|problem| {
                            panic!("{name}.md:{}: {problem}", block.line)
                        });
                        let (method, params) = match words
                            .iter()
                            .map(String::as_str)
                            .collect::<Vec<_>>()
                            .as_slice()
                        {
                            ["webcyclone", "ctl", method] => (method.to_string(), json!({})),
                            ["webcyclone", "ctl", method, "--json", object] => (
                                method.to_string(),
                                serde_json::from_str(object).unwrap_or_else(|error| {
                                    panic!(
                                        "{name}.md:{}: the parameters are not JSON: {error}",
                                        block.line
                                    )
                                }),
                            ),
                            _ => panic!(
                                "{name}.md:{}: `webcyclone ctl <method>` or `webcyclone ctl <method> --json '<object>'`",
                                block.line
                            ),
                        };
                        assert!(
                            table::find(&method).is_some(),
                            "{name}.md:{}: no method {method}",
                            block.line
                        );
                        let answer = match iter.next() {
                            Some(Part::Block(answer)) if answer.info == "json" => answer,
                            _ => panic!(
                                "{name}.md:{}: a call without its answer, a block ```json",
                                block.line
                            ),
                        };
                        steps.push(Step::Call {
                            method,
                            params,
                            answer,
                            line: block.line,
                        });
                    }
                    [_, path] => steps.push(Step::File {
                        path: path.to_string(),
                        text: text.to_owned(),
                        line: block.line,
                    }),
                    _ => {}
                }
            }
        }
    }
    steps
}

/// What the page shows of a run: the directories and the process as on the machine of a person, the ids of changes
/// in the order they appear.
struct Shown {
    paths: Vec<(String, &'static str)>,
    ids: Vec<(String, String)>,
}

impl Shown {
    fn new(settings: &Path, project: &Path) -> Self {
        let mut paths = Vec::new();
        for (real, shown) in [(settings, SHOWN_SETTINGS), (project, SHOWN_PROJECT)] {
            let absolute = std::path::absolute(real).unwrap();
            paths.push((absolute.display().to_string(), shown));
            if let Ok(canonical) = absolute.canonicalize() {
                paths.push((canonical.display().to_string(), shown));
            }
        }
        // The longest first: a directory inside another one is replaced before it.
        paths.sort_by_key(|(real, _)| std::cmp::Reverse(real.len()));
        Self {
            paths,
            ids: Vec::new(),
        }
    }

    /// A made-up id of a change that looks like one, the same for the same place in the order.
    fn made_up(index: usize) -> String {
        let mut state =
            0x9e37_79b9_7f4a_7c15_u64 ^ (index as u64 + 1).wrapping_mul(0x2545_f491_4f6c_dd1d);
        let mut id = String::new();
        while id.len() < 40 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            id.push_str(&format!("{state:016x}"));
        }
        id.truncate(40);
        id
    }

    fn is_id(text: &str) -> bool {
        text.len() == 40
            && text
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    }

    fn learn_ids(&mut self, value: &Value) {
        match value {
            Value::String(text) if Self::is_id(text) => {
                if !self.ids.iter().any(|(real, _)| real == text) {
                    let shown = Self::made_up(self.ids.len());
                    self.ids.push((text.clone(), shown));
                }
            }
            Value::Array(items) => items.iter().for_each(|item| self.learn_ids(item)),
            Value::Object(object) => object.values().for_each(|item| self.learn_ids(item)),
            _ => {}
        }
    }

    /// The parameters of a call of the page with the ids it shows made real again.
    fn unshow(&self, value: &Value) -> Value {
        match value {
            Value::String(text) => Value::String(
                self.ids
                    .iter()
                    .find(|(_, shown)| shown == text)
                    .map_or_else(|| text.clone(), |(real, _)| real.clone()),
            ),
            Value::Array(items) => {
                Value::Array(items.iter().map(|item| self.unshow(item)).collect())
            }
            Value::Object(object) => Value::Object(
                object
                    .iter()
                    .map(|(name, item)| (name.clone(), self.unshow(item)))
                    .collect(),
            ),
            other => other.clone(),
        }
    }

    fn text(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for (real, shown) in &self.paths {
            text = text.replace(real.as_str(), shown);
        }
        for (real, shown) in &self.ids {
            text = text.replace(real.as_str(), shown);
            text = text.replace(&real[..7], &shown[..7]);
        }
        text
    }

    /// The answer as the page shows it, but for the measured values and times.
    fn show(&self, value: &Value, key: Option<&str>) -> Value {
        match value {
            Value::String(text) => Value::String(self.text(text)),
            Value::Number(_) if key == Some("pid") => json!(SHOWN_PID),
            Value::Array(items) => {
                Value::Array(items.iter().map(|item| self.show(item, None)).collect())
            }
            Value::Object(object) => Value::Object(
                object
                    .iter()
                    .map(|(name, item)| (name.clone(), self.show(item, Some(name))))
                    .collect(),
            ),
            other => other.clone(),
        }
    }
}

fn is_time(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 20
        && bytes[4] == b'-'
        && bytes[10] == b'T'
        && bytes[19] == b'Z'
        && text.chars().filter(|c| c.is_ascii_digit()).count() == 14
}

/// Whether the answer is the one of the page: the same, but for the measured values and times, which only have to
/// be of their kind.
fn same(page: &Value, answer: &Value, key: Option<&str>) -> bool {
    match (page, answer) {
        (Value::Number(_), Value::Number(_)) if key.is_some_and(|key| MEASURED.contains(&key)) => {
            true
        }
        (Value::String(a), Value::String(b)) if is_time(a) && is_time(b) => true,
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b, None))
        }
        (Value::Object(a), Value::Object(b)) => {
            // The instance of a version just loaded has no memory to tell of while it is made, on a busy machine later
            // than the answer of a method that acts, which is asked once.
            let made_later = |name: &str| name == "memory_bytes";
            b.keys().all(|name| a.contains_key(name))
                && a.iter().all(|(name, a)| match b.get(name) {
                    Some(b) => same(a, b, Some(name)),
                    None => made_later(name),
                })
        }
        (a, b) => a == b,
    }
}

/// The measured values and the times of the answers as a person would see them: times a second apart in their order,
/// durations and memory of a plugin that ran.
fn made_up_measures(answers: &mut [Value]) {
    let mut times = std::collections::BTreeSet::new();
    fn collect(value: &Value, times: &mut std::collections::BTreeSet<String>) {
        match value {
            Value::String(text) if is_time(text) => {
                times.insert(text.clone());
            }
            Value::Array(items) => items.iter().for_each(|item| collect(item, times)),
            Value::Object(object) => object.values().for_each(|item| collect(item, times)),
            _ => {}
        }
    }
    answers
        .iter()
        .for_each(|answer| collect(answer, &mut times));
    let shown: BTreeMap<String, String> = times
        .into_iter()
        .enumerate()
        .map(|(index, time)| {
            let (hours, minutes, seconds) = SHOWN_TIME;
            let total = seconds + index as u32;
            let shown = format!(
                "2026-12-06T{:02}:{:02}:{:02}Z",
                hours + (minutes + total / 60) / 60,
                (minutes + total / 60) % 60,
                total % 60
            );
            (time, shown)
        })
        .collect();
    fn change(value: &mut Value, key: Option<&str>, shown: &BTreeMap<String, String>) {
        match value {
            Value::String(text) if is_time(text) => *text = shown[text.as_str()].clone(),
            Value::Number(number) => {
                let measured = number.as_u64().unwrap_or(0);
                let made_up = match key {
                    Some("milliseconds") => Some(3),
                    Some("total_microseconds" | "worst_microseconds") if measured > 0 => Some(1200),
                    Some("code_microseconds") if measured > 0 => Some(640),
                    Some("busiest_code_microseconds") if measured > 0 => Some(420),
                    Some("memory_bytes") if measured > 0 => Some(1_441_792),
                    _ => None,
                };
                if let Some(made_up) = made_up {
                    *value = json!(made_up);
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|item| change(item, None, shown)),
            Value::Object(object) => object
                .iter_mut()
                .for_each(|(name, item)| change(item, Some(name), shown)),
            _ => {}
        }
    }
    answers
        .iter_mut()
        .for_each(|answer| change(answer, None, &shown));
}

/// The answer of a call as `webcyclone ctl` prints it: the answer, or `{"error": …}`.
fn call(api: &control_calls::Api, method: &str, params: &Value) -> Value {
    match api.by(Face::Ctl, method, params.clone()) {
        Ok(answer) => answer,
        Err(error) => {
            let error: ApiError = error.into();
            json!({"error": errors::to_rpc(&error)})
        }
    }
}

/// A recipe running against an application of its own.
struct Run {
    name: &'static str,
    profile: Rc<Profile>,
    running: Running,
    page: String,
}

/// The engine and the converter compiled once for the tests of a run.
use crate::agents::support::cache;

impl Run {
    fn start(name: &'static str) -> Self {
        let page = std::fs::read_to_string(repository().join(FOLDER).join(format!("{name}.md")))
            .unwrap_or_else(|error| panic!("{FOLDER}/{name}.md: {error}"));
        let profile = Profile::new();
        let mut startup = profile.startup();
        startup.plugins.cache = Some(cache());
        let running = profile.start_with(startup);
        let config = profile.settings().parent().unwrap().to_owned();
        running.update(|cx| agent_changes::start(&Paths::new(&config), true, cx));
        // Third-party code waits for the first frame of the window of the project.
        running.settle();
        Self {
            name,
            profile,
            running,
            page,
        }
    }

    fn allow(&self, plugin: &str) {
        self.running.allow(plugin);
    }

    /// What the person's answer to the question about the compiler of Rust ends with: the compiler where WebCyclone
    /// installs it — the toolchain of the tests, without a download.
    fn install_the_compiler(&self) {
        let toolchain = std::env::var_os(TOOLCHAIN)
            .expect("a page that compiles runs with a toolchain of Rust");
        let root = self
            .running
            .app
            .rust_toolchain
            .root()
            .expect("the data directory of the test");
        std::fs::create_dir_all(root.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(toolchain, &root).unwrap();
    }

    /// Runs the page and checks it, or writes its answers; the folder of its plugin too.
    fn run(&self) {
        let name = self.name;
        let steps = steps(name, &self.page);
        let config = self.profile.settings().parent().unwrap().to_owned();
        let mut shown = Shown::new(&config, self.profile.project());
        let api = control_calls::api(&self.profile, &self.running);
        // Behind the making of the repository of the configuration in its queue: on a busy machine a first method
        // that writes would otherwise wait for it within its own time.
        api.call("changes.list", json!({}))
            .expect("the repository of the configuration is made");
        let mut folder: Option<PathBuf> = None;
        let mut plugin = String::new();
        let mut answers: Vec<(Block, Value)> = Vec::new();
        // By the plugin and the path in its folder.
        let mut files: BTreeMap<(String, String), String> = BTreeMap::new();
        for step in &steps {
            match step {
                Step::Call {
                    method,
                    params,
                    answer: block,
                    line,
                } => {
                    let expected: Option<Value> = (!is_update()).then(|| {
                        serde_json::from_str(&self.page[block.range.clone()]).unwrap_or_else(
                            |error| {
                                panic!("{name}.md:{}: the answer is not JSON: {error}", block.line)
                            },
                        )
                    });
                    let reads = table::find(method).unwrap().kind.is_read();
                    let started = Instant::now();
                    let mut previous: Option<Value> = None;
                    let params = shown.unshow(params);
                    let got = loop {
                        let answer = call(&api, method, &params);
                        let mut learned = Shown {
                            paths: shown.paths.clone(),
                            ids: shown.ids.clone(),
                        };
                        learned.learn_ids(&answer);
                        let showable = learned.show(&answer, None);
                        let done = match &expected {
                            Some(expected) => same(expected, &showable, None),
                            None => previous.as_ref() == Some(&showable),
                        };
                        if done || !reads || started.elapsed() > PATIENCE {
                            if let Some(expected) = &expected {
                                assert!(
                                    same(expected, &showable, None),
                                    "{FOLDER}/{name}.md:{line}: `{method}` answers otherwise than the page says.\n\
                                     The page:\n{}\nThe answer:\n{}\nIf the answer is right, run \
                                     `WEBCYCLONE_UPDATE_PLUGIN_API=1 cargo test -p webcyclone-app --test window \
                                     agents::recipes::` and read the difference of the page.",
                                    serde_json::to_string_pretty(&sorted(expected.clone()))
                                        .unwrap(),
                                    serde_json::to_string_pretty(&sorted(showable.clone()))
                                        .unwrap()
                                );
                            }
                            shown = learned;
                            break (answer, showable);
                        }
                        previous = Some(showable);
                        self.running.settle();
                        std::thread::sleep(Duration::from_millis(100));
                    };
                    if method == "plugins.create"
                        && let Some(made) = got.0["folder"].as_str()
                    {
                        folder = Some(PathBuf::from(made));
                        plugin = got.0["id"].as_str().unwrap_or_default().to_owned();
                        // An agent takes longer to write its files than the plugin to be registered: what the next
                        // answers say of its state is what one gets.
                        self.running
                            .until("the plugin made is registered", |running| {
                                running.app.registry.plugin(&plugin).is_some()
                            });
                    }
                    answers.push((block.clone(), got.1));
                }
                Step::File { path, text, line } => {
                    let target = match path.strip_prefix("<project>/") {
                        Some(path) => self.profile.project().join(path),
                        None => {
                            files.insert((plugin.clone(), path.clone()), text.clone());
                            folder
                                .as_ref()
                                .unwrap_or_else(|| {
                                    panic!("{name}.md:{line}: a file of a plugin before plugins.create made its folder")
                                })
                                .join(path)
                        }
                    };
                    crate::agents::control_actions::write(&target, text);
                }
                Step::PersonAllows { plugin } => self.allow(plugin),
                Step::PersonAllowsTheCompiler => self.install_the_compiler(),
            }
            self.running.settle();
        }
        self.finish(answers, files);
    }

    /// Writes or checks the answers of the page and the folder of its plugin — of its plugins, a folder each by id,
    /// when the page makes more than one.
    fn finish(&self, answers: Vec<(Block, Value)>, files: BTreeMap<(String, String), String>) {
        let name = self.name;
        let plugins: std::collections::BTreeSet<&String> =
            files.keys().map(|(plugin, _)| plugin).collect();
        let files: BTreeMap<String, String> = files
            .iter()
            .map(|((plugin, path), text)| match plugins.len() {
                1 => (path.clone(), text.clone()),
                _ => (format!("{plugin}/{path}"), text.clone()),
            })
            .collect();
        let folder = repository().join(FOLDER).join(name);
        if is_update() {
            let (blocks, mut values): (Vec<Block>, Vec<Value>) = answers.into_iter().unzip();
            made_up_measures(&mut values);
            let mut page = self.page.clone();
            for (block, value) in blocks.iter().zip(values).rev() {
                let text = serde_json::to_string_pretty(&sorted(value)).unwrap() + "\n";
                page.replace_range(block.range.clone(), &text);
            }
            std::fs::write(repository().join(FOLDER).join(format!("{name}.md")), page).unwrap();
            let _ = std::fs::remove_dir_all(&folder);
            for (path, text) in &files {
                crate::agents::control_actions::write(&folder.join(path), text);
            }
            return;
        }
        let mut on_disk = BTreeMap::new();
        if folder.exists() {
            read_folder(&folder, "", &mut on_disk);
        }
        assert_eq!(
            on_disk.keys().collect::<Vec<_>>(),
            files.keys().collect::<Vec<_>>(),
            "{FOLDER}/{name}/ has the files of the plugin of the page"
        );
        for (path, text) in &files {
            assert!(
                on_disk[path] == *text,
                "{FOLDER}/{name}/{path} is not the last version of the file on the page {name}.md"
            );
        }
    }
}

fn read_folder(dir: &Path, prefix: &str, files: &mut BTreeMap<String, String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        if name.starts_with('.') {
            continue;
        }
        let relative = format!("{prefix}{name}");
        if entry.path().is_dir() {
            read_folder(&entry.path(), &format!("{relative}/"), files);
        } else {
            files.insert(relative, std::fs::read_to_string(entry.path()).unwrap());
        }
    }
}

/// Runs the recipe `name`; the application stays for what the test checks besides. A page that compiles a port
/// without a toolchain of Rust for the tests is skipped, and says so: `None`.
fn recipe(name: &'static str) -> Option<Run> {
    let run = Run::start(name);
    let compiles = steps(name, &run.page)
        .iter()
        .any(|step| matches!(step, Step::PersonAllowsTheCompiler));
    if compiles && std::env::var_os(TOOLCHAIN).is_none() {
        eprintln!(
            "SKIPPED the recipe {name}: {TOOLCHAIN} names no toolchain of Rust (docs/decisions/0127)"
        );
        return None;
    }
    run.run();
    Some(run)
}

/// The texts of the notifications the person saw, in their order.
fn notifications(run: &Run) -> Vec<String> {
    let shown = run
        .running
        .app
        .services
        .notifications
        .history("en")
        .into_iter();
    shown.map(|shown| shown.text).collect()
}

/// AG-1, AG-7: the documentation by each face of the running application — the socket, `ctl` and the bridge of MCP:
/// `docs.list` lists the pages the binary has, `docs.get` gives the overview and a recipe with the texts of the
/// binary; an unknown page, a path out of the documentation and a parameter `docs.list` does not take are refused
/// alike.
#[test]
fn ag1_ag7_the_documentation_by_each_face() {
    use webcyclone_control_api::documentation;
    let profile = Profile::new();
    let running = profile.start();
    let api = control_calls::api(&profile, &running);
    let listed = api.faces("docs.list", json!({})).expect("the pages");
    assert_eq!(listed, json!({"pages": documentation::pages()}));
    assert_eq!(
        listed["pages"][0]["path"], "README.md",
        "the overview first"
    );
    let overview = api.faces("docs.get", json!({})).expect("the overview");
    assert_eq!(
        overview["text"],
        json!(documentation::file("README.md").unwrap())
    );
    let recipe = api
        .faces("docs.get", json!({"path": "recipes/first-command.md"}))
        .expect("a recipe");
    assert!(
        recipe["text"].as_str().unwrap().starts_with("# Recipe: "),
        "{recipe}"
    );
    let unknown = api.refused("docs.get", json!({"path": "recipes/first-comand.md"}));
    assert!(unknown.code == "docs.not-found", "{unknown:?}");
    let outside = api.refused("docs.get", json!({"path": "../../Cargo.toml"}));
    assert!(outside.code == "control.invalid-params", "{outside:?}");
    let extra = api.refused("docs.list", json!({"path": "README.md"}));
    assert!(extra.code == "control.invalid-params", "{extra:?}");
}

/// AG-7, AG-8: every page of the folder is a recipe this test runs, and every recipe has its page.
#[test]
fn ag7_ag8_every_page_of_recipes_runs() {
    let mut pages: Vec<String> = std::fs::read_dir(repository().join(FOLDER))
        .unwrap()
        .filter_map(|entry| {
            let name = entry.unwrap().file_name().into_string().unwrap();
            name.strip_suffix(".md").map(str::to_owned)
        })
        .collect();
    pages.sort();
    let mut recipes: Vec<String> = RECIPES.iter().map(|name| name.to_string()).collect();
    recipes.sort();
    assert_eq!(
        pages, recipes,
        "a page of {FOLDER} without its test below, or a test without its page"
    );
}

/// AG-7, AG-8: the parser of the pages reads a call with its answer, a file and the hand of the person, and refuses
/// what it cannot run.
#[test]
fn ag7_ag8_a_page_is_read_into_steps() {
    let page = "# R\n\n```sh\nwebcyclone ctl plugins.reload --json '{\"plugin\": \"acme.a\"}'\n```\n\n```json\n{}\n```\n\n\
                ```ts src/main.ts\nexport default {};\n```\n\n<!-- person: allow acme.a -->\n\n```toml\nnot a file\n```\n\n\
                <!-- person: allow the compiler of Rust -->\n";
    let read = steps("r", page);
    assert_eq!(read.len(), 4, "{read:?}");
    assert!(
        matches!(&read[0], Step::Call { method, params, .. } if method == "plugins.reload" && params["plugin"] == "acme.a")
    );
    assert!(
        matches!(&read[1], Step::File { path, text, .. } if path == "src/main.ts" && text == "export default {};\n")
    );
    assert!(matches!(&read[2], Step::PersonAllows { plugin } if plugin == "acme.a"));
    assert!(matches!(&read[3], Step::PersonAllowsTheCompiler));
    for broken in [
        "```sh\nwebcyclone ctl plugins.reload\n```\n",
        "```sh\nwebcyclone ctl no.such\n```\n\n```json\n{}\n```\n",
        "```sh\nwebcyclone ctl app.info --json \"{}\"\n```\n\n```json\n{}\n```\n",
        "```sh\nls\n```\n\n```json\n{}\n```\n",
    ] {
        let refused = std::panic::catch_unwind(|| steps("r", broken));
        assert!(refused.is_err(), "{broken}");
    }
}

/// AG-8: the comparison takes measured values and times by their kind and nothing else.
#[test]
fn ag8_measured_values_and_times_are_compared_by_their_kind() {
    let page = json!({"milliseconds": 3, "time": "2026-12-06T10:00:00Z", "calls": 1, "id": "a"});
    assert!(same(
        &page,
        &json!({"milliseconds": 912, "time": "2026-12-07T21:13:05Z", "calls": 1, "id": "a"}),
        None
    ));
    assert!(!same(
        &page,
        &json!({"milliseconds": 912, "time": "2026-12-07T21:13:05Z", "calls": 2, "id": "a"}),
        None
    ));
    assert!(!same(
        &page,
        &json!({"milliseconds": 3, "time": "yesterday", "calls": 1, "id": "a"}),
        None
    ));
    assert!(!same(
        &page,
        &json!({"milliseconds": 3, "time": "2026-12-06T10:00:00Z", "calls": 1}),
        None
    ));
    let mut shown = Shown::new(Path::new("/tmp/x/settings"), Path::new("/tmp/x/project"));
    let id = "0123456789abcdef0123456789abcdef01234567";
    let answer = json!({"change": id, "folder": "/tmp/x/settings/plugins/acme.a", "pid": 77, "subject": "0123456 back"});
    shown.learn_ids(&answer);
    let showable = shown.show(&answer, None);
    assert_eq!(showable["pid"], json!(SHOWN_PID));
    assert_eq!(
        showable["folder"],
        json!(format!("{SHOWN_SETTINGS}/plugins/acme.a"))
    );
    assert_ne!(showable["change"], json!(id));
    assert_eq!(
        showable["subject"].as_str().unwrap()[..7],
        showable["change"].as_str().unwrap()[..7]
    );
}

recipes! {
    ag7_ag8_recipe_first_command: "first-command" => |run: &Run| {
        assert!(notifications(run).contains(&"Hello, world!".to_owned()), "{:?}", notifications(run));
    },
    ag7_ag8_recipe_plugin_setting: "plugin-setting" => |run: &Run| {
        let settings = std::fs::read_to_string(run.profile.settings()).unwrap_or_default();
        assert!(!settings.contains("greeting"), "reset: {settings}");
    },
    ag7_ag8_recipe_key_binding: "key-binding" => |run: &Run| {
        let keymap = std::fs::read_to_string(run.profile.keymap()).unwrap();
        assert!(keymap.contains("cmd-k cmd-y"), "{keymap}");
    },
    ag7_ag8_recipe_tool_window: "tool-window",
    ag7_ag8_recipe_document_edit: "document-edit" => |run: &Run| {
        let on_disk = std::fs::read_to_string(run.profile.project().join("src/names.ts")).unwrap();
        assert_eq!(on_disk, "export const names = [\"ada\", \"grace\"];\n", "not saved: the disk keeps the old text");
    },
    ag7_ag8_recipe_permissions: "permissions",
    ag7_ag8_recipe_plugin_error: "plugin-error",
    ag7_ag8_recipe_record_and_test: "record-and-test" => |run: &Run| {
        assert!(notifications(run).contains(&"Counted 2".to_owned()), "{:?}", notifications(run));
    },
    ag7_ag8_recipe_roll_back: "roll-back" => |run: &Run| {
        assert!(!run.profile.plugins().join("acme.scratch").exists());
    },
    ag7_ag8_recipe_ide_settings: "ide-settings",
    ag7_ag12_recipe_port_to_rust: "port-to-rust" => |run: &Run| {
        let folder = run.profile.plugins().join("acme.letters");
        assert!(folder.join("rust/TASK.md").is_file() && folder.join("frozen/frozen.toml").is_file());
        // The gate turned the version in Rust on: its module is in the folder.
        assert!(folder.join(webcyclone_plugin_host::lifecycle::port::MODULE).is_file());
    },
}
