//! The thread of the requests of one press (R27, R28): it reads the environments, asks for the tokens, runs the scripts and
//! sends each request after the one before it.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use async_channel::Sender;
use rust_i18n::t;
use webcyclone_core::{
    Runtime, SettingsStore, UserPath,
    api::{
        processes::{EnvironmentVariable, ProcessCommand, ProcessOutput, Processes},
        settings::Settings as _,
        system::System,
        values::Value,
    },
    http::{
        self, Answer, Asks, Chance, Environments, Fill, HttpFile, Left, NoCode, Outgoing, Page,
        Refusal, Request, Secure, SignInRefused, Source, Told,
    },
    write_whole, writes,
};

use super::client::{Checked, Outcome, Remembered, Said};
use crate::bell::Bell;

/// The contribution of the process of a script.
pub const SCRIPT: &str = "editor.http-script";
/// The setting with the Node.js of the person.
const NODE: &str = "lsp.node";
/// So long a script may run.
const LONGEST_SCRIPT: Duration = Duration::from_secs(30);
/// So long the person may sign in.
const LONGEST_SIGN_IN: Duration = Duration::from_secs(5 * 60);
/// More of the output of a script is not kept.
const MOST_OUTPUT: usize = 8 * 1024 * 1024;

pub(super) fn node_of(settings: &SettingsStore) -> String {
    match settings.get(NODE.into()) {
        Ok(Value::Text(node)) if !node.trim().is_empty() => node.trim().to_owned(),
        _ => "node".to_owned(),
    }
}

/// What a thread needs to send requests.
pub(super) struct Work {
    pub requests: Vec<(u64, Request)>,
    pub file: Arc<HttpFile>,
    /// The text of the file: the scripts are in it.
    pub text: String,
    /// The directory of the file, and the root of the project.
    pub directory: PathBuf,
    pub root: PathBuf,
    pub environment: Option<String>,
    /// Where what cannot go through a pipe waits.
    pub aside: PathBuf,
    pub cookies: PathBuf,
    pub remembered: Arc<Mutex<Remembered>>,
    /// What runs the scripts: the Node.js of the person, as for the other tools of the project.
    pub processes: Arc<dyn Processes>,
    /// Where it is, when the settings do not say: a program that was started from the Dock has not the `PATH` of the shell.
    pub user_path: UserPath,
    /// Opens the page of a sign-in in the browser of the person.
    pub system: Arc<dyn System>,
    pub runtime: Arc<dyn Runtime>,
    pub node: String,
    pub is_cancelled: Arc<AtomicBool>,
    pub says: Sender<Said>,
    pub bell: Bell,
}

/// The values of the environment, and what is not one of them.
struct Known {
    values: BTreeMap<String, String>,
    secure: Secure,
}

impl Work {
    pub fn run(self) {
        let environments = environments(&self.root, &self.directory);
        let known = environments.map(|it| Known {
            values: it.of(self.environment.as_deref()),
            secure: it.secure(self.environment.as_deref()),
        });
        let curl = http::curl(Some(&self.root));
        for (id, request) in &self.requests {
            let has_scripts = request.before.is_some() || request.after.is_some();
            let mut checked = Checked::default();
            let answer = match (self.is_cancelled(), &known, &curl) {
                (true, ..) => Err(t!("editor.http.cancelled").into_owned()),
                (_, Err(reason), _) | (_, _, Err(reason)) => Err(reason.clone()),
                (false, Ok(known), Ok(curl)) => self.one(request, known, curl, &mut checked),
            };
            let outcome = match answer {
                Ok(answer) => Outcome::Answered(Arc::new(answer)),
                Err(reason) => Outcome::Failed(reason),
            };
            let said = Said {
                id: *id,
                outcome,
                checked: has_scripts.then_some(checked),
            };
            if self.says.try_send(said).is_err() {
                return; // the window is gone
            }
            self.bell.ring();
        }
    }

    fn is_cancelled(&self) -> bool {
        self.is_cancelled.load(Ordering::SeqCst)
    }

    fn remembered(&self) -> MutexGuard<'_, Remembered> {
        self.remembered
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The scripts before the request, the request, the scripts after it.
    fn one(
        &self,
        request: &Request,
        known: &Known,
        curl: &Path,
        checked: &mut Checked,
    ) -> Result<Answer, String> {
        let mut values = known.values.clone();
        for id in http::sign_ins(request) {
            let token = self.token(&id, known, curl)?;
            values.insert(http::token_name(&id), token);
        }
        // What a script needs of the request is known before it is filled: a value it sets may be missing yet.
        let mut variables = BTreeMap::new();
        for source in self.scripts(request.before.as_ref()) {
            let raw = Outgoing {
                method: request.verb().to_owned(),
                address: request.address.text.clone(),
                headers: request
                    .headers
                    .iter()
                    .map(|header| (header.name.text.clone(), header.value.text.clone()))
                    .collect(),
                ..Outgoing::default()
            };
            let left = self.script(&source, &raw, None, &variables, &values);
            variables = self.keep(left, checked)?;
        }
        // The ones of a script count before everything else, the global ones before the environment.
        values.extend(self.remembered().globals.clone());
        values.extend(variables.clone());
        let own = self.file.variables.iter();
        let own: Vec<_> = own
            .filter(|field| !variables.contains_key(&field.name.text))
            .cloned()
            .collect();
        let mut fill = Fill {
            file: &own,
            environment: &values,
            chance: Chance::default(),
        };
        let outgoing = http::outgoing(request, &mut fill, &self.directory);
        let mut outgoing = outgoing.map_err(|refusal| words_of(&refusal))?;
        outgoing.way = http::Way {
            digest: outgoing.way.digest.take(),
            cookies: Some(self.cookies.clone()),
            ..known.secure.way.clone()
        };
        let answer = http::send(curl, &outgoing, &self.aside, &|| self.is_cancelled())?;
        for source in self.scripts(request.after.as_ref()) {
            let left = self.script(&source, &outgoing, Some(&answer), &variables, &values);
            // The answer is there, whatever its script does.
            match self.keep(left, checked) {
                Ok(set) => variables = set,
                Err(reason) => checked.error = Some(reason),
            }
        }
        if let Some((path, is_over)) = &request.saves_to {
            let path = self.directory.join(&path.text);
            save(&path, *is_over, &answer.body).map_err(|error| {
                let path = path.display().to_string();
                t!("editor.http.not_saved", path = path, reason = error).into_owned()
            })?;
        }
        Ok(answer)
    }

    /// The token of a sign-in: the one from before while it counts.
    fn token(&self, id: &str, known: &Known, curl: &Path) -> Result<String, String> {
        let key = (self.environment.clone(), id.to_owned());
        if let Some((token, ends)) = self.remembered().tokens.get(&key)
            && ends.is_none_or(|ends| Instant::now() < ends)
        {
            return Ok(token.clone());
        }
        let mut fill = Fill {
            file: &self.file.variables,
            environment: &known.values,
            chance: Chance::default(),
        };
        let asks = known.secure.asks(id, &mut fill);
        let asks = match asks.map_err(|refused| words_of_a_sign_in(id, &refused))? {
            Asks::Server(asks) => *asks,
            Asks::InTheBrowser(page) => self.in_the_browser(id, &page)?,
        };
        let answer = http::send(curl, &asks, &self.aside, &|| self.is_cancelled())?;
        let (token, lives) = http::token_of(&answer).map_err(|reason| {
            t!("editor.http.no_token", name = id, reason = reason).into_owned()
        })?;
        // A little earlier than the server says: the request has its own way to go.
        let ends =
            lives.map(|lives| Instant::now() + lives.saturating_sub(Duration::from_secs(10)));
        self.remembered().tokens.insert(key, (token.clone(), ends));
        Ok(token)
    }

    /// The person signs in on the page of the server in their browser; the request that makes a token of what it brings.
    fn in_the_browser(&self, id: &str, page: &Page) -> Result<Outgoing, String> {
        let failed = |why: NoCode| words_of_no_code(id, &why);
        let door = page.door().map_err(failed)?;
        let back = door.address().to_owned();
        let opened = self.system.open_url(page.address(&back));
        futures_lite::future::block_on(opened).map_err(|error| error.message)?;
        let words = t!("editor.http.signed_in");
        let is_cancelled = || self.is_cancelled();
        let code = door.wait(page, &words, LONGEST_SIGN_IN, &is_cancelled);
        Ok(page.asks(&back, &code.map_err(failed)?))
    }

    fn scripts(&self, range: Option<&std::ops::Range<usize>>) -> Vec<Source> {
        range.map_or_else(Vec::new, |range| http::scripts(&self.text, range))
    }

    /// What a script left: the variables of the request.
    fn keep(
        &self,
        left: Result<Left, String>,
        checked: &mut Checked,
    ) -> Result<BTreeMap<String, String>, String> {
        let left = left?;
        checked.tests.extend(left.tests);
        checked.log.extend(left.log);
        self.remembered().globals = left.globals;
        Ok(left.variables)
    }

    fn script(
        &self,
        source: &Source,
        request: &Outgoing,
        answer: Option<&Answer>,
        variables: &BTreeMap<String, String>,
        environment: &BTreeMap<String, String>,
    ) -> Result<Left, String> {
        let (code, directory) = match source {
            Source::Code(code) => (code.clone(), self.directory.clone()),
            Source::File(path) => {
                let path = self.directory.join(path);
                let code = fs::read_to_string(&path).map_err(|error| {
                    let path = path.display();
                    t!("editor.http.no_script", path = path, reason = error).into_owned()
                })?;
                let directory = path.parent().unwrap_or(&self.directory).to_owned();
                (code, directory)
            }
        };
        let mark = format!("webcyclone-{:x}:", (Chance::default().next)());
        let globals = self.remembered().globals.clone();
        let told = Told {
            request,
            answer,
            globals: &globals,
            variables,
            environment,
        };
        let module = http::module(&code, told, &mark);
        let ran = futures_lite::future::block_on(self.node(module, &directory));
        let (output, errors, code) = ran?;
        let left = http::left(&output, &mark);
        match (left, code) {
            (Some(left), Some(0)) => Ok(left),
            _ => {
                let reason = http::reason(&errors, &directory);
                Err(t!("editor.http.script_failed", reason = reason).into_owned())
            }
        }
    }

    /// Runs a module to its end: what it wrote, on both outputs, and its code.
    async fn node(
        &self,
        module: String,
        directory: &Path,
    ) -> Result<(String, String, Option<i32>), String> {
        let environment = match self.node.contains('/') {
            true => Vec::new(),
            false => {
                let path = self.user_path.get().await;
                vec![EnvironmentVariable::set("PATH", path.path.as_str())]
            }
        };
        let command = ProcessCommand {
            directory: Some(directory.to_string_lossy().into_owned()),
            environment,
            ..ProcessCommand::new(self.node.clone(), ["--input-type=module", "-"])
        };
        let started = self.processes.start(SCRIPT.into(), command).await;
        let number = started.map_err(|error| {
            t!(
                "editor.http.no_node",
                program = self.node,
                reason = error.message
            )
            .into_owned()
        })?;
        let _ = self.processes.write(number, module.into_bytes());
        let _ = self.processes.close_input(number);
        let (mut output, mut errors) = (Vec::new(), Vec::new());
        let ends = Instant::now() + LONGEST_SCRIPT;
        let code = loop {
            let next = async { Some(self.processes.read(number).await) };
            let tick = async {
                self.runtime.timer(Duration::from_millis(100)).await;
                None
            };
            match futures_lite::future::or(next, tick).await {
                Some(Ok(ProcessOutput::Standard(bytes))) if output.len() < MOST_OUTPUT => {
                    output.extend(bytes);
                }
                Some(Ok(ProcessOutput::Error(bytes))) if errors.len() < MOST_OUTPUT => {
                    errors.extend(bytes);
                }
                Some(Ok(ProcessOutput::Exited(code))) => break code,
                Some(Ok(_)) => {}
                Some(Err(error)) => return Err(error.message),
                None if self.is_cancelled() || Instant::now() > ends => {
                    let _ = self.processes.kill(number);
                    let count = LONGEST_SCRIPT.as_secs();
                    return Err(match self.is_cancelled() {
                        true => t!("editor.http.cancelled").into_owned(),
                        false => t!("editor.http.long_script", count = count).into_owned(),
                    });
                }
                None => {}
            }
        };
        let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
        Ok((text(output), text(errors), code))
    }
}

/// A request with its values as a command of `curl`.
pub(super) fn command_of(
    file: &HttpFile,
    request: &Request,
    values: &BTreeMap<String, String>,
    directory: &Path,
) -> Result<String, String> {
    let mut fill = Fill {
        file: &file.variables,
        environment: values,
        chance: Chance::default(),
    };
    let outgoing = http::outgoing(request, &mut fill, directory);
    let outgoing = outgoing.map_err(|refusal| words_of(&refusal))?;
    Ok(http::to_curl(&outgoing))
}

fn words_of_no_code(id: &str, why: &NoCode) -> String {
    match why {
        NoCode::Cancelled => t!("editor.http.sign_in_cancelled", name = id),
        NoCode::TooLate => t!("editor.http.sign_in_too_late", name = id),
        NoCode::NotHere(address) => t!("editor.http.not_here", name = id, address = address),
        NoCode::NoPort(reason) => t!("editor.http.no_port", name = id, reason = reason),
        NoCode::Refused(reason) => t!("editor.http.no_token", name = id, reason = reason),
    }
    .into_owned()
}

fn words_of_a_sign_in(id: &str, refused: &SignInRefused) -> String {
    match refused {
        SignInRefused::Unknown => t!("editor.http.no_sign_in", name = id),
        SignInRefused::Grant(kind) => t!("editor.http.no_grant", name = id, kind = kind),
        SignInRefused::NoAddress => t!("editor.http.no_token_address", name = id),
        SignInRefused::System(reason) => t!("editor.http.no_token", name = id, reason = reason),
        SignInRefused::Variable(name) => {
            t!("editor.http.unknown", names = format!("{{{{{name}}}}}"))
        }
    }
    .into_owned()
}

/// `>> path` keeps a file that is there and takes the next name; `>>! path` writes over it.
fn save(path: &Path, is_over: bool, body: &[u8]) -> std::io::Result<()> {
    let mut free = path.to_owned();
    let mut number = 1;
    while !is_over && free.exists() {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let ending = path
            .extension()
            .map(|it| format!(".{}", it.to_string_lossy()));
        free.set_file_name(format!("{name}-{number}{}", ending.unwrap_or_default()));
        number += 1;
    }
    if let Some(directory) = free.parent() {
        writes::create_dir_all(directory, None)?;
    }
    let mut partial = free.clone().into_os_string();
    partial.push(".partial");
    write_whole(&free, Path::new(&partial), body)
}

/// Why a request is not sent, for the person.
fn words_of(refusal: &Refusal) -> String {
    match refusal {
        Refusal::Unknown(names) => {
            let names: Vec<String> = names.iter().map(|name| format!("{{{{{name}}}}}")).collect();
            t!("editor.http.unknown", names = names.join(", "))
        }
        Refusal::File(path, reason) => {
            t!(
                "editor.http.no_body",
                path = path.display(),
                reason = reason
            )
        }
        Refusal::NoAddress => t!("editor.http.no_address"),
        Refusal::Header(name) => t!("editor.http.wrong_header", name = name),
    }
    .into_owned()
}

/// The environments of the directories from the root of the project to the one of the file: the nearer one counts first. A
/// file outside of the project has the ones of its root.
pub(super) fn environments(root: &Path, directory: &Path) -> Result<Environments, String> {
    let above = directory.ancestors().take_while(|it| it.starts_with(root));
    let mut directories: Vec<&Path> = above.collect();
    directories.reverse();
    if directories.is_empty() {
        directories.push(root);
    }
    let mut environments = Environments::default();
    for directory in directories {
        for name in http::FILES {
            let path = directory.join(name);
            // A file that is not there says nothing.
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            environments.read(&text, directory).map_err(|reason| {
                let path = path.display();
                t!(
                    "editor.http.wrong_environments",
                    path = path,
                    reason = reason
                )
                .into_owned()
            })?;
        }
    }
    Ok(environments)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R27, RN-98: the nearer file with environments counts before the ones above it, and the private one before the other;
    /// what is over the project is not read.
    #[test]
    fn r27_rn98_the_nearest_environment_counts() {
        let top = tempfile::tempdir().unwrap();
        let root = top.path().join("shop");
        let inside = root.join("api");
        fs::create_dir_all(&inside).unwrap();
        let write = |path: PathBuf, text: &str| fs::write(path, text).unwrap();
        write(top.path().join(http::FILES[0]), r#"{"over": {}}"#);
        write(
            root.join(http::FILES[0]),
            r#"{"dev": {"a": 1, "b": 1, "c": 1}}"#,
        );
        write(root.join(http::FILES[1]), r#"{"dev": {"b": 2, "c": 2}}"#);
        write(
            inside.join(http::FILES[0]),
            r#"{"dev": {"c": 3}, "own": {}}"#,
        );
        let read = environments(&root, &inside).unwrap();
        assert_eq!(read.names().collect::<Vec<_>>(), ["dev", "own"]);
        let values: Vec<String> = read.of(Some("dev")).into_values().collect();
        assert_eq!(values, ["1", "2", "3"]);
        write(inside.join(http::FILES[1]), "{");
        let error = environments(&root, &inside).unwrap_err();
        assert!(error.contains(http::FILES[1]), "{error}");
        // A file of requests that is in no project has the ones of the project of the window.
        let read = environments(&root, top.path()).unwrap();
        assert_eq!(read.names().collect::<Vec<_>>(), ["dev"]);
    }

    /// R27, RN-97: `>>` takes the next name, `>>!` writes over the file.
    #[test]
    fn r27_rn97_an_answer_is_saved() {
        let top = tempfile::tempdir().unwrap();
        let path = top.path().join("out/a.json");
        for body in ["1", "2"] {
            save(&path, false, body.as_bytes()).unwrap();
        }
        save(&path, true, b"3").unwrap();
        let read = |name: &str| fs::read_to_string(top.path().join("out").join(name)).unwrap();
        assert_eq!(
            (read("a.json"), read("a-1.json")),
            ("3".to_owned(), "2".to_owned())
        );
        assert_eq!(fs::read_dir(top.path().join("out")).unwrap().count(), 2);
    }
}
