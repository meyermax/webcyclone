//! The benchmark against applications that behave in every possible way. They are scripts, so no screen
//! is needed. Each test runs the kind of number it is about; one runs them all.
#![cfg(target_os = "macos")]

use std::{
    fs,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

use webcyclone_app_benchmark::{
    Application, Launcher, Method, Numbers, Places, Plugins, STAGE_4_TYPING, TYPING, measure,
    plugins, source,
};

const METHOD: Method = Method {
    warm_ups: 1,
    startups: 3,
    memory_launches: 1,
    keystrokes: 2,
    opens: 1,
    settle: Duration::from_millis(50),
    memory_pause: Duration::from_millis(10),
    limit: Duration::from_secs(20),
    measuring_limit: Duration::from_secs(20),
    server_limit: Duration::from_secs(5),
    attempts: 3,
    pause: Duration::from_millis(50),
    queries: &["UserProfileCard"],
    search_launches: 1,
    large_project_files: 10,
    activations: 1,
    edits: 2,
};

/// Says what an application that works says, and goes on. With third-party plugins it makes the engine and the
/// converter after the first frame.
const WORKS: &str = "\
echo startup main
echo 'a message about something else'
echo startup first-frame
echo startup content active 1440x900@2
case $WEBCYCLONE_CONFIG_DIR in *examples*|*small*) echo startup wasm engine; echo startup wasm converter;; esac
[ $1 != --benchmark ] || findings $2
exec sleep 60";

/// What it says when it measures itself. `server` starts its language server: a child that is written
/// down, so the test sees that it ends with the application.
const FINDINGS: &str = "\
server() {
  sleep 60 &
  echo $! >> \"$servers\"
}
findings() {
  echo 'a message about something else'
  case $1 in
  open:*) echo benchmark text 48000; echo benchmark highlighting 300000;;
  typing:2:*) echo benchmark keystroke 100 200 3000 9000; echo benchmark keystroke 0 2000 4000 8000;;
  server:open:*) server; echo benchmark server 2500000;;
  server:typing:2:*) server; echo benchmark server 2500000;
    echo benchmark keystroke 100 200 3000 9000; echo benchmark keystroke 0 2000 4000 8000;
    echo benchmark completion-list 1;;
  search:*) echo benchmark list 120000; for i in 1 2 3 4 5 6 7 8 9 10; do echo benchmark search 11000; done;;
  git:typing:2:*|stream:*:typing:2:*)
    echo benchmark keystroke 100 200 3000 9000; echo benchmark keystroke 0 2000 4000 8000;;
  terminal:git:open:*) echo benchmark text 48000; echo benchmark highlighting 300000;;
  plugins:*:wake:*) for command in $(echo \"${1#*wake:}\" | tr ',' ' '); do echo benchmark activation 3000; done;;
  plugins:*:reload:2:*) echo benchmark reload 60000; echo benchmark reload 80000;;
  plugins:1:typing:2:lines.jsonl)
    echo benchmark keystroke 100 200 3000 9000; echo benchmark keystroke 0 2000 4000 8000;
    echo benchmark plugin acme.lines registered 0 0;;
  plugins:1:typing:2:*)
    echo benchmark keystroke 100 200 3000 9000; echo benchmark keystroke 0 2000 4000 8000;
    echo benchmark plugin acme.endless running 120 117;;
  esac
  echo benchmark done
}";

struct Fake {
    directory: tempfile::TempDir,
    binary: PathBuf,
}

impl Fake {
    /// Every launch adds a line to the file `launches`: the number of the process and what it is given.
    fn new(script: &str) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let binary = directory.path().join("application");
        let launches = directory.path().join("launches");
        let servers = directory.path().join("servers");
        let text = format!(
            "#!/bin/sh\n[ -z \"$WARM_UP\" ] || exit 0\nlaunches='{}'\nservers='{}'\n\
             echo \"$$ $* $WEBCYCLONE_CONFIG_DIR\" >> \"$launches\"\n{FINDINGS}\n{script}\n",
            launches.display(),
            servers.display()
        );
        fs::write(&binary, text).unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
        // The system may take seconds to let a new script run; after that it is quick.
        let warm_up = Command::new(&binary).env("WARM_UP", "1").status();
        assert!(warm_up.unwrap().success());
        Self { directory, binary }
    }

    fn application<'a>(&'a self, project: &'a str, config: &'a str) -> Application<'a> {
        self.with_plugins(project, config, Plugins::None)
    }

    fn with_plugins<'a>(
        &'a self,
        project: &'a str,
        config: &'a str,
        plugins: Plugins,
    ) -> Application<'a> {
        Application {
            binary: &self.binary,
            project: Path::new(project),
            config: Path::new(config),
            plugins,
        }
    }

    fn app(&self) -> Application<'_> {
        self.application("/the/project", "/the/config")
    }

    fn with_server(&self) -> Application<'_> {
        self.application("/the/reference", "/the/config-with-server")
    }

    fn measure(&self, method: &Method) -> (Result<Numbers, String>, Vec<String>) {
        let places = Places {
            fixture: self.app(),
            reference: self.application("/the/reference", "/the/config-without-server"),
            with_server: self.with_server(),
            large: self.application("/the/large", "/the/config"),
            repository: self.application("/the/repository", "/the/config-repository"),
            trusted: self.application("/the/project", "/the/config-trusted"),
            examples: self.with_plugins("/the/project", "/the/config-examples", Plugins::Some),
            examples_without_cache: self.with_plugins(
                "/the/project",
                "/the/config-examples",
                Plugins::WithoutCache,
            ),
            small_plugins: self.with_plugins("/the/project", "/the/config-small", Plugins::Some),
            looping_plugin: self.with_plugins("/the/project", "/the/config-looping", Plugins::Some),
            grammar_plugin: self.with_plugins(
                "/the/grammar-project",
                "/the/config-grammar",
                Plugins::Some,
            ),
        };
        let mut said = Vec::new();
        let mut before = |what: &str| said.push(format!("before {what}"));
        let mut told = Vec::new();
        let numbers = measure(
            &places,
            method,
            &mut |what| told.push(what.to_owned()),
            &mut before,
        );
        said.extend(told);
        (numbers, said)
    }

    /// Runs one kind of number: `phase` gets the launcher.
    fn phase<T>(
        &self,
        method: &Method,
        phase: impl FnOnce(&mut Launcher, &Self) -> Result<T, String>,
    ) -> (Result<T, String>, Vec<String>, usize) {
        let mut said = Vec::new();
        let mut say = |what: &str| said.push(what.to_owned());
        let mut launcher = Launcher::new(method, &mut say);
        let result = phase(&mut launcher, self);
        let repeated = launcher.repeated;
        drop(launcher);
        (result, said, repeated)
    }

    fn startup_error(&self, method: &Method) -> String {
        let (result, _, _) = self.phase(method, |launcher, fake| launcher.startup(&fake.app(), ""));
        result.unwrap_err()
    }

    fn lines(&self, name: &str) -> Vec<String> {
        // Without launches there is no file.
        let text = fs::read_to_string(self.directory.path().join(name)).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    fn launches(&self) -> Vec<String> {
        self.lines("launches")
    }
}

impl Drop for Fake {
    /// Nothing outlives its launch, whatever it ended with: neither the application nor its server. The
    /// signal that ends them comes from another process and takes its moment, longer on a busy machine.
    fn drop(&mut self) {
        let servers = self.lines("servers");
        let launches = self.launches().into_iter().chain(servers);
        for launch in launches {
            let process = launch.split(' ').next().unwrap().to_owned();
            let is_alive = || {
                let mut look = Command::new("/bin/ps");
                let found = look.args(["-o", "pid=", "-p", &process]).output().unwrap();
                found.status.success()
            };
            let deadline = Instant::now() + Duration::from_secs(10);
            while is_alive() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(20));
            }
            assert!(thread::panicking() || !is_alive(), "{launch} is alive");
        }
    }
}

#[test]
fn qa1_an_application_that_works_is_measured() {
    let fake = Fake::new(WORKS);
    let (numbers, said) = fake.measure(&METHOD);
    let numbers = numbers.unwrap();
    assert_eq!(numbers.window, "1440x900@2");
    assert_eq!(numbers.repeated, 0);
    assert!(numbers.first.is_some());
    assert!(numbers.main.min > 0.);
    assert!(numbers.startup.min >= numbers.main.min);
    assert!(numbers.reference_startup.min > 0.);
    let typed = |index: usize| numbers.typing[index].describe();
    let stage_3 = |index: usize| numbers.stage_3.typing[index].describe();
    let stage_4 = |index: usize| numbers.stage_4.typing[index].describe();
    let expected = [
        "before the startup",
        "before the memory",
        "before the opening",
        "before typing, empty file",
        "before typing, 5k lines",
        "before typing, 100k lines",
        "before the startup on the reference project",
        "before the memory with the reference project",
        "before the memory with a file of 100k lines",
        "before the memory of the language server",
        "before typing, empty file with the server",
        "before typing, 5k lines with the server",
        "before typing, 100k lines with the server",
        "before the search",
        "before typing, 5k lines in a repository of 50k commits",
        "before typing, 5k lines with yes in the terminal",
        "before typing, 5k lines with cat in the terminal",
        "before the startup in a repository of 50k commits",
        "before the memory with the plugins of stage 3",
        "before the first activation, the engine compiled again",
        "before the first activation",
        "before the startup with the examples of plugins",
        "before the memory with the examples of plugins",
        "before the reload of a draft",
        "before the memory with 0 plugins woken",
        "before the memory with 1 plugins woken",
        "before the memory with 10 plugins woken",
        "before the memory with 50 plugins woken",
        "before typing, 5k lines with a plugin that loops at each edit",
        "before typing, 5k lines next to it, without the plugin",
        "before typing, 10k lines of a language of a plugin with a grammar",
        "1 warm-up launches",
        "3 launches for the startup",
        "1 launches for the memory",
        "1 launches that open a file",
        "2 keystrokes, empty file",
        &typed(0),
        "2 keystrokes, 5k lines",
        &typed(1),
        "2 keystrokes, 100k lines",
        &typed(2),
        "1 warm-up launches on the reference project",
        "3 launches for the startup on the reference project",
        "1 launches for the memory with the reference project",
        "1 launches for the memory with a file of 100k lines",
        "1 launches for the memory with the language server",
        "2 keystrokes, empty file with the server",
        &typed(3),
        "2 keystrokes, 5k lines with the server",
        &typed(4),
        "2 keystrokes, 100k lines with the server",
        &typed(5),
        "1 launches that search for `UserProfileCard`",
        "2 keystrokes, 5k lines in a repository of 50k commits",
        &stage_3(0),
        "2 keystrokes, 5k lines with yes in the terminal",
        &stage_3(1),
        "2 keystrokes, 5k lines with cat in the terminal",
        &stage_3(2),
        "1 warm-up launches in a repository of 50k commits",
        "3 launches for the startup in a repository of 50k commits",
        "1 launches for the memory with the log of the repository and a terminal",
        "1 launches for the first activation, the engine and the converter compiled again",
        "1 launches for the first activation, from the cache",
        "1 warm-up launches with the three examples in the folder of plugins",
        "3 launches for the startup with the three examples in the folder of plugins",
        "1 launches for the memory with the three examples in the folder of plugins",
        "2 edits of the source of a draft",
        "  p50 60.0 ms, p95 80.0 ms, worst 80.0 ms",
        "1 launches for the memory with 50 small plugins, 0 of them woken",
        "1 launches for the memory with 50 small plugins, 1 of them woken",
        "1 launches for the memory with 50 small plugins, 10 of them woken",
        "1 launches for the memory with 50 small plugins, 50 of them woken",
        "2 keystrokes, 5k lines with a plugin that loops at each edit",
        &stage_4(0),
        "2 keystrokes, 5k lines next to it, without the plugin",
        &stage_4(1),
        "2 keystrokes, 10k lines of a language of a plugin with a grammar",
        &stage_4(2),
    ];
    assert_eq!(said, expected);

    let startup = "--report-startup".to_owned();
    let benchmark = |scenario: &str| format!("--benchmark {scenario}");
    let mut expected: Vec<String> = vec![startup.clone(); 5];
    expected.extend(
        [
            "open:package-00/large.ts",
            "typing:2:package-00/empty.ts",
            "typing:2:package-00/medium.ts",
            "typing:2:package-00/large.ts",
        ]
        .map(benchmark),
    );
    let expected = expected
        .into_iter()
        .map(|asked| format!("{asked} /the/project /the/config"));
    let mut expected: Vec<String> = expected.collect();
    let reference = "/the/reference /the/config-without-server";
    expected.extend(vec![format!("{startup} {reference}"); 4]);
    for scenario in [
        "open:src/compiler/transformers/es2015.ts",
        "open:webcyclone-benchmark/large.ts",
    ] {
        expected.push(format!("{} {reference}", benchmark(scenario)));
    }
    let with_server = "/the/reference /the/config-with-server";
    for scenario in [
        "server:open:src/compiler/transformers/es2015.ts",
        "server:typing:2:webcyclone-benchmark/empty.ts",
        "server:typing:2:webcyclone-benchmark/medium.ts",
        "server:typing:2:webcyclone-benchmark/large.ts",
    ] {
        expected.push(format!("{} {with_server}", benchmark(scenario)));
    }
    expected.push(format!(
        "{} /the/large /the/config",
        benchmark("search:UserProfileCard")
    ));
    let repository = "/the/repository /the/config-repository";
    expected.push(format!(
        "{} {repository}",
        benchmark("git:typing:2:package-00/medium.ts")
    ));
    for scenario in [
        "stream:yes:typing:2:package-00/medium.ts",
        "stream:cat:../stream.txt:typing:2:package-00/medium.ts",
    ] {
        expected.push(format!(
            "{} /the/project /the/config-trusted",
            benchmark(scenario)
        ));
    }
    expected.extend(vec![format!("{startup} {repository}"); 4]);
    expected.push(format!(
        "{} {repository}",
        benchmark("terminal:git:open:package-00/medium.ts")
    ));
    let examples = "/the/project /the/config-examples";
    let wake = benchmark("plugins:3:wake:acme.hello.greet");
    expected.extend(vec![format!("{wake} {examples}"); 2]);
    expected.extend(vec![format!("{startup} {examples}"); 5]);
    let small = "/the/project /the/config-small";
    expected.push(format!(
        "{} {small}",
        benchmark("plugins:50:reload:2:bench.plugin-01.version")
    ));
    expected.push(format!("{startup} {small}"));
    for count in [1, 10, 50] {
        let wake = plugins::registered(50, &plugins::wake(count));
        expected.push(format!("{} {small}", benchmark(&wake)));
    }
    for (scenario, place) in [
        (
            "plugins:1:typing:2:package-00/medium.ts",
            "/the/project /the/config-looping",
        ),
        ("typing:2:package-00/medium.ts", "/the/project /the/config"),
        (
            "plugins:1:typing:2:lines.jsonl",
            "/the/grammar-project /the/config-grammar",
        ),
    ] {
        expected.push(format!("{} {place}", benchmark(scenario)));
    }
    let launches = fake.launches();
    let launches: Vec<&str> = launches
        .iter()
        .map(|launch| launch.split_once(' ').unwrap().1)
        .collect();
    assert_eq!(launches, expected);
    assert_eq!(
        fake.lines("servers").len(),
        4,
        "a server in each launch with it"
    );
}

#[test]
fn qa1_what_the_application_measures_itself_becomes_numbers() {
    let fake = Fake::new(WORKS);
    let (numbers, _) = fake.measure(&METHOD);
    let numbers = numbers.unwrap();
    let open = [numbers.open_text, numbers.open_highlighting];
    assert_eq!(open.map(|open| open.median), [48., 300.]);
    let names: Vec<_> = numbers.typing.iter().map(|it| it.scenario).collect();
    assert_eq!(names, TYPING);
    for typing in &numbers.typing {
        let near = |one: f64, other: f64| (one - other).abs() < 1e-6;
        assert!(near(typing.latency.p50, 3.3), "{typing:?}");
        assert!(near(typing.latency.max, 6.), "{typing:?}");
        assert!(near(typing.shown.p50, 8.), "{typing:?}");
        assert!(near(typing.handled.max, 2.), "{typing:?}");
        assert!(typing.describe().contains("p99   6.00"), "{typing:?}");
        let with_server = typing.scenario.with_server;
        assert_eq!(typing.with_list, with_server.then_some(1), "{typing:?}");
        assert_eq!(typing.server_work.is_some(), with_server, "{typing:?}");
    }
    assert_eq!(numbers.server_answer.median, 2500.);
    // A `sleep` takes little memory, but some.
    assert!(numbers.server_memory.min > 0., "{numbers:?}");
    assert_eq!(numbers.search.first_results.p99, 11.);
    assert_eq!(numbers.search.list.median, 120.);

    // Stage 4: what the examples made of WASM, the activations, the reloads, the plugin that loops.
    let stage_4 = &numbers.stage_4;
    assert_eq!(stage_4.wasm, ["engine", "converter"]);
    assert_eq!(stage_4.first_activation.median, 3.);
    assert_eq!(stage_4.first_activation_without_cache.median, 3.);
    assert_eq!(stage_4.activation.max, 3., "{stage_4:?}");
    assert_eq!([stage_4.reload.p50, stage_4.reload.max], [60., 80.]);
    let counts: Vec<usize> = stage_4.woken.iter().map(|woken| woken.count).collect();
    assert_eq!(counts, [0, 1, 10, 50]);
    assert!(stage_4.woken.iter().all(|woken| woken.memory.min > 0.));
    assert_eq!([stage_4.looping_calls, stage_4.looping_stopped], [120, 117]);
    let names: Vec<_> = stage_4.typing.iter().map(|it| it.scenario).collect();
    assert_eq!(names, STAGE_4_TYPING);
}

/// PL-3, docs/decisions/0083: an application without a third-party plugin that makes the engine of wasmtime, the
/// converter or a grammar fails the run, also when it says so after the project is shown; with plugins it is told.
#[test]
fn pl3_an_application_that_makes_wasm_without_plugins_fails_the_benchmark() {
    let after = WORKS.replace(
        "exec sleep 60",
        "sleep 0.02; echo startup wasm engine; exec sleep 60",
    );
    let fake = Fake::new(&after);
    let (startup, _, _) = fake.phase(&METHOD, |launcher, fake| launcher.startup(&fake.app(), ""));
    let error = startup.unwrap_err();
    assert!(
        error.starts_with(
            "the application started to make WASM without a third-party plugin: engine (PL-3)"
        ),
        "{error}"
    );
    assert_eq!(fake.launches().len(), 1, "nobody tries again");

    let (startup, _, _) = fake.phase(&METHOD, |launcher, fake| {
        let examples = fake.with_plugins("/the/project", "/the/config-other", Plugins::Some);
        launcher.startup(&examples, "")?;
        assert_eq!(launcher.wasm, ["engine"]);
        Ok(())
    });
    startup.unwrap();
}

/// What wasmtime compiled is forgotten before each launch that measures the first activation without it: the
/// application finds no `plugin-cache` in the directory of the user.
#[test]
fn pl17_the_first_activation_without_the_cache_finds_nothing_compiled() {
    let fake = Fake::new(&format!(
        "[ ! -d \"$WEBCYCLONE_CONFIG_DIR/{}\" ] || echo \"$$\" >> \"$launches.cached\"\n{WORKS}",
        plugins::CACHE
    ));
    let config = tempfile::tempdir().unwrap();
    let path = config.path().to_str().unwrap();
    let cached = |fake: &Fake| fake.lines("launches.cached").len();
    for (plugins, launches_with_a_cache) in [(Plugins::Some, 1), (Plugins::WithoutCache, 0)] {
        fs::create_dir_all(config.path().join(plugins::CACHE).join("engine")).unwrap();
        let before = cached(&fake);
        let (activation, said, _) = fake.phase(&METHOD, |launcher, fake| {
            let application = fake.with_plugins("/the/project", path, plugins);
            launcher.activation(&application, ", here")
        });
        assert_eq!(activation.unwrap().median, 3.);
        assert_eq!(said, ["1 launches for the first activation, here"]);
        assert_eq!(cached(&fake) - before, launches_with_a_cache, "{plugins:?}");
    }
    assert!(!config.path().join(plugins::CACHE).exists());
}

/// PL-21: every edit of the draft is a number, and the first activation is one number of its launch.
#[test]
fn pl21_an_application_that_does_not_measure_every_edit_fails_the_benchmark() {
    let fewer = FINDINGS.replace("echo benchmark reload 60000; ", "");
    let fake = Fake::new(&format!("{fewer}\n{WORKS}"));
    let (reload, _, _) = fake.phase(&METHOD, |launcher, fake| {
        launcher.reload(&fake.with_plugins("/the/project", "/the/config-small", Plugins::Some))
    });
    assert_eq!(
        reload.unwrap_err(),
        "the application did not measure every edit"
    );

    let twice = FINDINGS.replace(
        "do echo benchmark activation 3000; done;;",
        "do echo benchmark activation 3000; echo benchmark activation 3000; done;;",
    );
    let fake = Fake::new(&format!("{twice}\n{WORKS}"));
    let (activation, _, _) = fake.phase(&METHOD, |launcher, fake| {
        launcher.activation(
            &fake.with_plugins("/the/project", "/the/config-examples", Plugins::Some),
            "",
        )
    });
    assert_eq!(
        activation.unwrap_err(),
        "the application did not measure the activation of the plugin"
    );
}

/// PL-16, AR-4: typing while a plugin loops counts only if its limit stopped it meanwhile.
#[test]
fn pl16_typing_while_a_plugin_loops_needs_the_plugin_stopped_by_its_limit() {
    let never = FINDINGS.replace("acme.endless running 120 117", "acme.endless running 120 0");
    let fake = Fake::new(&format!("{never}\n{WORKS}"));
    let (numbers, _) = fake.measure(&METHOD);
    let error = numbers.unwrap_err();
    assert!(
        error.starts_with(
            "the plugin that loops was not stopped by its limit while the keys were typed"
        ),
        "{error}"
    );
}

/// The numbers of a part of the keystrokes would look better than the application is.
#[test]
fn qa1_an_application_that_does_not_measure_everything_fails_the_benchmark() {
    let keystroke = "echo benchmark keystroke 0 2000 4000 8000;;";
    let fewer = FINDINGS.replace(keystroke, ";;");
    let fake = Fake::new(&format!("{fewer}\n{WORKS}"));
    let (typed, _, _) = fake.phase(&METHOD, |launcher, fake| {
        launcher.typing(&fake.app(), TYPING[1])
    });
    assert_eq!(
        typed.unwrap_err(),
        "the application did not measure every keystroke"
    );
    // With the server: also without the moment the server answered, so without its work.
    let no_answer = FINDINGS.replace("server; echo benchmark server 2500000;\n", "server;\n");
    assert_ne!(no_answer, FINDINGS);
    let fake = Fake::new(&format!("{no_answer}\n{WORKS}"));
    let (typed, _, _) = fake.phase(&METHOD, |launcher, fake| {
        launcher.typing(&fake.with_server(), TYPING[4])
    });
    assert_eq!(
        typed.unwrap_err(),
        "the application did not measure every keystroke"
    );

    for part in [
        "echo benchmark text 48000;",
        "echo benchmark highlighting 300000;;",
    ] {
        let replacement = if part.ends_with(";;") { ";;" } else { "" };
        let part = FINDINGS.replace(part, replacement);
        let fake = Fake::new(&format!("{part}\n{WORKS}"));
        let (opened, _, _) = fake.phase(&METHOD, |launcher, fake| {
            launcher.opening(&fake.app(), source::LARGE.path)
        });
        assert_eq!(
            opened.unwrap_err(),
            "the application did not measure how a file opens"
        );
    }

    let unlisted = FINDINGS.replace("echo benchmark list 120000; ", "");
    let fake = Fake::new(&format!("{unlisted}\n{WORKS}"));
    let (searched, _, _) = fake.phase(&METHOD, |launcher, fake| launcher.search(&fake.app()));
    assert_eq!(
        searched.unwrap_err(),
        "the application did not say when the list was built"
    );
}

#[test]
fn qa1_an_application_that_cannot_measure_itself_fails_the_benchmark() {
    for (findings, problem) in [
        (
            "echo benchmark failed the tab is gone",
            "cannot measure: the tab is gone",
        ),
        ("exit 5", "ended (exit status: 5) while it measured"),
        ("sleep 60", "did not measure within 1 s"),
    ] {
        let fake = Fake::new(&format!("findings() {{ {findings}; }}\n{WORKS}"));
        let method = Method {
            measuring_limit: Duration::from_secs(1),
            ..METHOD
        };
        let (opened, _, _) = fake.phase(&method, |launcher, fake| {
            launcher.opening(&fake.app(), source::LARGE.path)
        });
        assert_eq!(opened.unwrap_err(), format!("the application {problem}"));
    }
}

/// The user looked at something else while it typed, with the server or without it.
#[test]
fn qa1_an_application_that_was_disturbed_while_it_measured_measures_again() {
    // Each way to be disturbed once, each kind of typing once.
    for (disturbed, scenario) in [
        ("benchmark disturbed", TYPING[3]),
        ("startup hidden", TYPING[0]),
    ] {
        let fake = Fake::new(&format!(
            "case $(wc -l < \"$launches\") in\n\
             *1|*2) findings() {{ echo benchmark keystroke 0 9000000 0 0; echo {disturbed}; }};;\n\
             esac\n{WORKS}"
        ));
        let (typed, said, repeated) = fake.phase(&METHOD, |launcher, fake| {
            let app = if scenario.with_server {
                fake.with_server()
            } else {
                fake.app()
            };
            launcher.typing(&app, scenario)
        });
        let typed = typed.unwrap();
        assert_eq!(repeated, 2);
        assert!(typed.latency.max < 1000., "{typed:?}");
        assert_eq!(fake.launches().len(), 3);
        assert!(
            said.iter().any(|said| said.contains("not active")),
            "{said:?}"
        );
    }
    let always = Fake::new(&format!(
        "findings() {{ echo benchmark disturbed; }}\n{WORKS}"
    ));
    let (typed, _, _) = always.phase(&METHOD, |launcher, fake| {
        launcher.typing(&fake.app(), TYPING[0])
    });
    let error = typed.unwrap_err();
    assert!(
        error.starts_with("3 launches one after another were disturbed"),
        "{error}"
    );
}

/// The system checks a new binary: the first launch is told and not counted.
#[test]
fn qa1_the_warm_up_is_not_counted() {
    let fake = Fake::new(&format!(
        "case $(wc -l < \"$launches\") in *1) sleep 1.5;; esac\n{WORKS}"
    ));
    let (startup, _, _) = fake.phase(&METHOD, |launcher, fake| launcher.startup(&fake.app(), ""));
    let startup = startup.unwrap();
    let first = startup.first.clone().unwrap();
    assert!(first.content >= Duration::from_millis(1500), "{first:?}");
    assert!(startup.content.max < 1500., "{startup:?}");
    assert!(startup.main.max < 1500., "{startup:?}");
}

/// Every kind of time: the start of the process to the line.
#[test]
fn qa1_the_startup_is_the_time_to_the_project() {
    let fake = Fake::new(&WORKS.replace(
        "echo startup first-frame",
        "sleep 0.3; echo startup first-frame; sleep 0.3",
    ));
    let method = Method {
        warm_ups: 0,
        startups: 2,
        ..METHOD
    };
    let (startup, _, _) = fake.phase(&method, |launcher, fake| launcher.startup(&fake.app(), ""));
    let startup = startup.unwrap();
    // Upper limits would depend on the load of the machine.
    assert!(startup.content.min >= 600., "{startup:?}");
    assert!(
        startup.main.min <= startup.content.min - 600.,
        "{startup:?}"
    );
}

#[test]
fn qa1_an_application_that_crashes_fails_the_benchmark() {
    let fake = Fake::new("echo startup main; echo 'error: it is broken' >&2; exit 3");
    let error = fake.startup_error(&METHOD);
    assert!(
        error.contains("ended (exit status: 3) before it showed the project")
            && error.contains("the last milestone: main;")
            && error.ends_with("it wrote: error: it is broken"),
        "{error}"
    );
    assert_eq!(fake.launches().len(), 1, "nobody tries again");
}

/// Without the window server it waits forever.
#[test]
fn qa1_an_application_that_hangs_fails_the_benchmark() {
    let limit = Duration::from_secs(2);
    let hangs = |script: &str, last: &str| {
        let fake = Fake::new(script);
        let began = Instant::now();
        let error = fake.startup_error(&Method { limit, ..METHOD });
        let expected = format!(
            "the application did not show the project within 2 s (the last milestone: {last})"
        );
        assert_eq!(error, expected);
        assert!(began.elapsed() < limit * 4);
        assert_eq!(fake.launches().len(), 1);
    };
    thread::scope(|scope| {
        scope.spawn(|| hangs("exec sleep 60", "none"));
        let without_screen = "main; it drew nothing, as without a screen";
        scope.spawn(|| hangs("echo startup main; exec sleep 60", without_screen));
        let shown = "echo startup main; echo startup first-frame; exec sleep 60";
        scope.spawn(|| hangs(shown, "first frame"));
    });
}

/// What it shows would be measured without the project.
#[test]
fn qa1_an_application_without_a_project_fails_the_benchmark() {
    let fake = Fake::new(
        "echo startup main; echo startup first-frame; \
         echo startup failed project /no such: there is no such directory; exec sleep 60",
    );
    let began = Instant::now();
    assert_eq!(
        fake.startup_error(&METHOD),
        "the application cannot show the project: project /no such: there is no such directory"
    );
    assert!(began.elapsed() < METHOD.limit, "it does not wait for it");
    assert_eq!(fake.launches().len(), 1, "nobody tries again");
}

/// Without it the time of the system cannot be told from the time of the application.
#[test]
fn qa1_a_report_without_its_beginning_fails_the_benchmark() {
    let fake = Fake::new(&WORKS.replace("echo startup main\n", ""));
    assert_eq!(
        fake.startup_error(&METHOD),
        "the application showed the project without `startup main`"
    );
}

#[test]
fn qa1_an_application_that_dies_while_its_memory_is_measured_fails_the_benchmark() {
    let fake = Fake::new(&WORKS.replace("exec sleep 60", "sleep 0.3; exit 7"));
    let method = Method {
        settle: Duration::from_secs(1),
        ..METHOD
    };
    let (memory, _, _) = fake.phase(&method, |launcher, fake| {
        launcher.memory(&fake.app(), None, "")
    });
    assert_eq!(
        memory.unwrap_err(),
        "the application ended (exit status: 7) after it showed the project"
    );
}

/// The window of the first launch is behind another one, the window of the second one is not active.
#[test]
fn qa1_a_disturbed_launch_is_repeated_and_not_counted() {
    let fake = Fake::new(&format!(
        "case $(wc -l < \"$launches\") in\n\
         *1) echo startup main; sleep 0.5; echo startup hidden; exec sleep 60;;\n\
         *2) echo startup main; sleep 0.5; echo startup content inactive 9x9@1; exec sleep 60;;\n\
         esac\n{WORKS}"
    ));
    let method = Method {
        warm_ups: 0,
        ..METHOD
    };
    let (startup, said, repeated) = fake.phase(&method, |launcher, fake| {
        let startup = launcher.startup(&fake.app(), "");
        assert_eq!(launcher.windows, ["1440x900@2"]);
        startup
    });
    startup.unwrap();
    assert_eq!(repeated, 2);
    assert_eq!(fake.launches().len(), 2 + 3);
    assert!(said.iter().any(|said| said.contains("out of sight")));
    assert!(said.iter().any(|said| said.contains("not active")));
}

/// The memory of the application, not of the benchmark.
#[test]
fn qa1_the_memory_is_the_one_of_the_application() {
    let big = "exec /usr/bin/perl -e '$x = \"a\" x (200 << 20); sleep 60'";
    let fake = Fake::new(&WORKS.replace("exec sleep 60", big));
    let method = Method {
        settle: Duration::from_secs(1),
        ..METHOD
    };
    let (memory, _, _) = fake.phase(&method, |launcher, fake| {
        launcher.memory(&fake.app(), None, "")
    });
    let memory = memory.unwrap();
    for size in [memory.total, memory.without_graphics, memory.peak] {
        assert!((200. ..900.).contains(&size.min), "{memory:?}");
    }
    assert_eq!(memory.server, None);
}

/// The memory of the server is its own, the one of the application without it; the server ends with it.
#[test]
fn qa1_the_memory_of_the_language_server_is_its_own() {
    let big = FINDINGS.replace(
        "  sleep 60 &\n",
        "  /usr/bin/perl -e '$x = \"a\" x (150 << 20); sleep 60' &\n",
    );
    let fake = Fake::new(&format!("{big}\n{WORKS}"));
    let method = Method {
        settle: Duration::from_secs(1),
        ..METHOD
    };
    let scenario = "server:open:src/compiler/transformers/es2015.ts";
    let (memory, said, _) = fake.phase(&method, |launcher, fake| {
        launcher.memory(
            &fake.with_server(),
            Some(scenario),
            " with the language server",
        )
    });
    let memory = memory.unwrap();
    let server = memory.server.unwrap();
    assert!((150. ..600.).contains(&server.min), "{memory:?}");
    assert!(memory.total.max < 100., "{memory:?}");
    assert_eq!(memory.server_answer.unwrap().median, 2500.);
    assert_eq!(said, ["1 launches for the memory with the language server"]);
    assert_eq!(fake.lines("servers").len(), 1);
}

/// The memory without a server is not the one with it, and the other way round.
#[test]
fn qa1_a_server_where_none_may_run_or_none_where_one_must_fails_the_benchmark() {
    let fake = Fake::new(&WORKS.replace("exec sleep 60", "server; exec sleep 60"));
    let (memory, _, _) = fake.phase(&METHOD, |launcher, fake| {
        launcher.memory(&fake.app(), Some("open:a.ts"), "")
    });
    let error = memory.unwrap_err();
    assert!(
        error.starts_with("the application runs a program next to it (["),
        "{error}"
    );

    let fake = Fake::new(&format!("{}\n{WORKS}", FINDINGS.replace("server; ", "")));
    let (memory, _, _) = fake.phase(&METHOD, |launcher, fake| {
        launcher.memory(&fake.with_server(), Some("server:open:a.ts"), "")
    });
    assert_eq!(
        memory.unwrap_err(),
        "the application runs no language server next to it"
    );
}

/// What the server does while the keys are typed is seen: its time of the processor in that while.
#[test]
fn qa1_typing_with_the_server_counts_the_list_and_the_work_of_the_server() {
    // It works for 30 s at most: a benchmark that does not end it must not leave it working. The keys are
    // typed until it has worked 1 s of the processor, not for 1 s: a busy machine gives it a part of a
    // processor (0.14 s in a second once, docs/plans/stage-2a/report-step-1-flaky-tests.md).
    let working = FINDINGS
        .replace(
            "  sleep 60 &\n",
            "  /usr/bin/perl -e '$end = time + 30; 1 while time < $end' &\n",
        )
        .replace(
            "echo benchmark server 2500000;\n",
            // In a subshell: the benchmark counts the children of the application, and the short programs of
            // the wait would be among them.
            "echo benchmark server 2500000; worker=$!;\n    \
             (while case \"$(ps -o time= -p $worker)\" in *:00.*) true;; *) false;; esac; \
             do sleep 0.05; done);\n",
        );
    let fake = Fake::new(&format!("{working}\n{WORKS}"));
    let (typed, said, _) = fake.phase(&METHOD, |launcher, fake| {
        launcher.typing(&fake.with_server(), TYPING[5])
    });
    let typed = typed.unwrap();
    assert_eq!(typed.with_list, Some(1));
    let work = typed.server_work.unwrap();
    assert!((0.3..30.).contains(&work), "{typed:?}");
    assert!(
        said[1].contains("the list of completions was in the frame of 1 keystrokes"),
        "{said:?}"
    );
}

#[test]
fn qa1_every_query_is_searched_in_launches_of_its_own() {
    let fake = Fake::new(WORKS);
    let method = Method {
        queries: &["a", "b/c"],
        search_launches: 2,
        ..METHOD
    };
    let (searched, said, _) = fake.phase(&method, |launcher, fake| launcher.search(&fake.app()));
    let searched = searched.unwrap();
    assert_eq!(searched.list.median, 120.);
    assert_eq!(searched.first_results.max, 11.);
    assert_eq!(
        said,
        [
            "2 launches that search for `a`",
            "2 launches that search for `b/c`"
        ]
    );
    let launches = fake.launches();
    let asked: Vec<&str> = launches
        .iter()
        .map(|launch| launch.split(' ').nth(2).unwrap())
        .collect();
    assert_eq!(asked, ["search:a", "search:a", "search:b/c", "search:b/c"]);
}

/// Three times in a row is too much, three times in all is not.
#[test]
fn qa1_the_attempts_are_counted_for_each_launch() {
    let fake = Fake::new(&format!(
        "case $(wc -l < \"$launches\") in\n\
         *' 1'|*' 2'|*' 4'|*' 5') echo startup main; echo startup hidden; exec sleep 60;;\n\
         esac\n{WORKS}"
    ));
    let method = Method {
        warm_ups: 0,
        ..METHOD
    };
    let (startup, _, repeated) =
        fake.phase(&method, |launcher, fake| launcher.startup(&fake.app(), ""));
    startup.unwrap();
    assert_eq!(repeated, 4);
    assert_eq!(fake.launches().len(), 4 + 3);
}

/// The user looked at something else while the memory was measured.
#[test]
fn qa1_a_window_that_goes_away_while_its_memory_is_measured_is_measured_again() {
    let goes_away = "echo startup main; echo startup content active 9x9@1; sleep 0.2; echo startup hidden; \
                     exec sleep 60";
    let fake = Fake::new(&format!(
        "case $(wc -l < \"$launches\") in\n*1) {goes_away};;\nesac\n{WORKS}"
    ));
    let method = Method {
        settle: Duration::from_millis(600),
        ..METHOD
    };
    let (memory, _, repeated) = fake.phase(&method, |launcher, fake| {
        launcher.memory(&fake.app(), None, "")
    });
    memory.unwrap();
    assert_eq!(repeated, 1);
    assert_eq!(fake.launches().len(), 2, "the first one was repeated");

    let always = Fake::new(goes_away);
    let (memory, _, _) = always.phase(&method, |launcher, fake| {
        launcher.memory(&fake.app(), None, "")
    });
    let error = memory.unwrap_err();
    assert!(error.contains("out of sight"), "{error}");
    assert_eq!(always.launches().len(), 3);
}

#[test]
fn qa1_an_application_nobody_can_see_fails_the_benchmark() {
    for (line, why) in [
        ("startup hidden", "out of sight"),
        ("startup content inactive 9x9@1", "not active"),
    ] {
        let fake = Fake::new(&format!("echo startup main; echo {line}; exec sleep 60"));
        let error = fake.startup_error(&METHOD);
        assert!(
            error.starts_with("3 launches one after another were disturbed") && error.contains(why),
            "{error}"
        );
        assert_eq!(fake.launches().len(), 3);
    }
}

/// Numbers that were taken in different windows are seen in the row.
#[test]
fn qa1_windows_that_differ_are_all_named() {
    let fake = Fake::new(&WORKS.replace("1440x900@2", "$(($(wc -l < \"$launches\") % 2 + 1))x9@2"));
    let (_, _, _) = fake.phase(&METHOD, |launcher, fake| {
        launcher.startup(&fake.app(), "")?;
        assert_eq!(launcher.windows, ["2x9@2", "1x9@2"]);
        Ok(())
    });
}

#[test]
fn qa1_a_binary_that_is_not_there_is_named() {
    let mut said = |_: &str| {};
    let mut launcher = Launcher::new(&METHOD, &mut said);
    let application = Application {
        binary: Path::new("/no/such/webcyclone"),
        project: Path::new("/"),
        config: Path::new("/"),
        plugins: Plugins::None,
    };
    let error = launcher.startup(&application, "").unwrap_err();
    assert!(
        error.starts_with("cannot start /no/such/webcyclone"),
        "{error}"
    );
}

#[test]
fn qa1_without_launches_there_is_no_number() {
    let fake = Fake::new(WORKS);
    let method = Method {
        startups: 0,
        ..METHOD
    };
    assert_eq!(fake.startup_error(&method), "nothing was measured");
}

/// The program itself: the trend is looked at before anything is started or downloaded.
#[test]
fn qa1_the_program_checks_the_trend_first() {
    let repository = tempfile::tempdir().unwrap();
    let trend = repository.path().join("docs/benchmarks/trend.tsv");
    fs::create_dir_all(trend.parent().unwrap()).unwrap();
    let run = |arguments: &[&str]| {
        let mut program = Command::new(env!("CARGO_BIN_EXE_webcyclone-app-benchmark"));
        let output = program.args(arguments).output().unwrap();
        let errors = String::from_utf8(output.stderr).unwrap();
        (output.status.code(), errors)
    };
    let path = repository.path().display().to_string();
    let cache = repository.path().join("cache");
    let cache = cache.display().to_string();
    let arguments = ["/no/such/binary", &path, &cache];
    let (code, errors) = run(&arguments);
    assert_eq!(code, Some(1));
    assert!(errors.starts_with("benchmark: cannot read"), "{errors}");
    fs::write(&trend, "something else\n").unwrap();
    let (code, errors) = run(&arguments);
    assert_eq!(code, Some(1));
    assert!(errors.contains("other columns"), "{errors}");
    assert!(!Path::new(&cache).exists(), "nothing is downloaded");
    for wrong in [
        &["--fast", "a", "b", "c"][..],
        &[],
        &["a", "b"],
        &["a", "b", "c", "d"],
    ] {
        let (code, errors) = run(wrong);
        assert_eq!(code, Some(2));
        assert!(errors.starts_with("Usage:"), "{errors}");
    }
}
