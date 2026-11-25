//! The benchmark against applications that behave in every possible way. They are scripts, so no screen
//! is needed.
#![cfg(target_os = "macos")]

use std::{
    fs,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

use webcyclone_app_benchmark::{Application, Method, Numbers, measure};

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
    attempts: 3,
    pause: Duration::from_millis(50),
};

/// Launches that measure themselves: they open a file and type in three ones.
const MEASURE_THEMSELVES: usize = 1 + 3;

/// Says what an application that works says, and goes on.
const WORKS: &str = "\
echo startup main
echo 'a message about something else'
echo startup first-frame
echo startup content active 1440x900@2
[ $1 != --benchmark ] || findings $2
exec sleep 60";

/// What it says when it measures itself.
const FINDINGS: &str = "\
findings() {
  echo 'a message about something else'
  case $1 in
  open:*) echo benchmark text 48000; echo benchmark highlighting 300000;;
  typing:2:*) echo benchmark keystroke 100 200 3000 9000; echo benchmark keystroke 0 2000 4000 8000;;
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
        let text = format!(
            "#!/bin/sh\n[ -z \"$WARM_UP\" ] || exit 0\nlaunches='{}'\n\
             echo \"$$ $* $WEBCYCLONE_CONFIG_DIR\" >> \"$launches\"\n{FINDINGS}\n{script}\n",
            launches.display()
        );
        fs::write(&binary, text).unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
        // The system may take seconds to let a new script run; after that it is quick.
        let warm_up = Command::new(&binary).env("WARM_UP", "1").status();
        assert!(warm_up.unwrap().success());
        Self { directory, binary }
    }

    fn measure(&self, method: &Method) -> (Result<Numbers, String>, Vec<String>) {
        let application = Application {
            binary: &self.binary,
            project: Path::new("/the/project"),
            config: Path::new("/the/config"),
        };
        let mut said = Vec::new();
        let numbers = measure(&application, method, |what| said.push(what.to_owned()));
        (numbers, said)
    }

    fn error(&self, method: &Method) -> String {
        let (numbers, _) = self.measure(method);
        numbers.unwrap_err()
    }

    fn launches(&self) -> Vec<String> {
        // Without launches there is no file.
        let text = fs::read_to_string(self.directory.path().join("launches")).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }
}

impl Drop for Fake {
    /// Nothing outlives its launch, whatever it ended with.
    fn drop(&mut self) {
        for launch in self.launches() {
            let process = launch.split(' ').next().unwrap().to_owned();
            let mut look = Command::new("/bin/ps");
            let found = look.args(["-o", "pid=", "-p", &process]).output().unwrap();
            let is_alive = found.status.success();
            assert!(thread::panicking() || !is_alive, "{launch} is alive");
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
    assert_eq!(
        said,
        [
            "1 warm-up launches",
            "3 launches for the startup",
            "1 launches for the memory",
            "1 launches that open a file",
            "2 keystrokes, empty file",
            &numbers.typing[0].describe(),
            "2 keystrokes, 5k lines",
            &numbers.typing[1].describe(),
            "2 keystrokes, 100k lines",
            &numbers.typing[2].describe(),
        ]
    );
    let launches = fake.launches();
    assert_eq!(launches.len(), 5 + MEASURE_THEMSELVES);
    let (startups, themselves) = launches.split_at(5);
    let measured = [
        "open:package-00/large.ts",
        "typing:2:package-00/empty.ts",
        "typing:2:package-00/medium.ts",
        "typing:2:package-00/large.ts",
    ];
    let measured = measured.map(|scenario| format!("--benchmark {scenario}"));
    let asked = ["--report-startup".to_owned()];
    let expected = asked.iter().cycle().take(5).chain(&measured);
    for (launch, asked) in startups.iter().chain(themselves).zip(expected) {
        let launch = launch.split_once(' ').unwrap().1;
        assert_eq!(launch, format!("{asked} /the/project /the/config"));
    }
}

#[test]
fn qa1_what_the_application_measures_itself_becomes_numbers() {
    let fake = Fake::new(WORKS);
    let (numbers, _) = fake.measure(&METHOD);
    let numbers = numbers.unwrap();
    let open = [numbers.open_text, numbers.open_highlighting];
    assert_eq!(open.map(|open| open.median), [48., 300.]);
    let names: Vec<_> = numbers.typing.iter().map(|it| it.scenario.name).collect();
    assert_eq!(names, ["empty file", "5k lines", "100k lines"]);
    for typing in &numbers.typing {
        let near = |one: f64, other: f64| (one - other).abs() < 1e-6;
        assert!(near(typing.latency.p50, 3.3), "{typing:?}");
        assert!(near(typing.latency.max, 6.), "{typing:?}");
        assert!(near(typing.shown.p50, 8.), "{typing:?}");
        assert!(near(typing.handled.max, 2.), "{typing:?}");
        assert!(typing.describe().contains("p99   6.00"), "{typing:?}");
    }
}

/// The numbers of a part of the keystrokes would look better than the application is.
#[test]
fn qa1_an_application_that_does_not_measure_everything_fails_the_benchmark() {
    let keystroke = "echo benchmark keystroke 0 2000 4000 8000;;";
    let fewer = FINDINGS.replace(keystroke, ";;");
    let fake = Fake::new(&format!("{fewer}\n{WORKS}"));
    assert_eq!(
        fake.error(&METHOD),
        "the application did not measure every keystroke"
    );
    for part in [
        "echo benchmark text 48000;",
        "echo benchmark highlighting 300000;;",
    ] {
        let replacement = if part.ends_with(";;") { ";;" } else { "" };
        let part = FINDINGS.replace(part, replacement);
        let fake = Fake::new(&format!("{part}\n{WORKS}"));
        assert_eq!(
            fake.error(&METHOD),
            "the application did not measure how a file opens"
        );
    }
}

#[test]
fn qa1_an_application_that_cannot_measure_itself_fails_the_benchmark() {
    for (findings, problem) in [
        (
            "echo benchmark failed the tab is gone",
            "cannot measure: the tab is gone",
        ),
        ("exit 5", "ended (exit status: 5) while it measured"),
        ("sleep 60", "did not measure within 2 s"),
    ] {
        let fake = Fake::new(&format!("findings() {{ {findings}; }}\n{WORKS}"));
        let error = fake.error(&Method {
            startups: 1,
            measuring_limit: Duration::from_secs(2),
            ..METHOD
        });
        assert_eq!(error, format!("the application {problem}"));
    }
}

/// The user looked at something else while it typed.
#[test]
fn qa1_an_application_that_was_disturbed_while_it_measured_measures_again() {
    for disturbed in ["benchmark disturbed", "startup hidden"] {
        let fake = Fake::new(&format!(
            "case $(wc -l < \"$launches\") in\n\
             *3|*4) findings() {{ echo benchmark keystroke 0 9000000 0 0; echo {disturbed}; }};;\n\
             esac\n{WORKS}"
        ));
        let method = Method {
            warm_ups: 0,
            startups: 1,
            ..METHOD
        };
        let (numbers, said) = fake.measure(&method);
        let numbers = numbers.unwrap();
        assert_eq!(numbers.repeated, 2);
        assert!(numbers.typing[0].latency.max < 1000., "{numbers:?}");
        assert_eq!(fake.launches().len(), 2 + 2 + MEASURE_THEMSELVES);
        assert!(
            said.iter().any(|said| said.contains("not active")),
            "{said:?}"
        );
    }
    let always = Fake::new(&format!(
        "findings() {{ echo benchmark disturbed; }}\n{WORKS}"
    ));
    let error = always.error(&METHOD);
    assert!(
        error.starts_with("3 launches one after another were disturbed"),
        "{error}"
    );
}

/// The system checks a new binary: the first launch is told and not counted.
#[test]
fn qa1_the_warm_up_is_not_counted() {
    let fake = Fake::new(&format!(
        "case $(wc -l < \"$launches\") in *1) sleep 3;; esac\n{WORKS}"
    ));
    let (numbers, _) = fake.measure(&METHOD);
    let numbers = numbers.unwrap();
    let first = numbers.first.clone().unwrap();
    assert!(first.content >= Duration::from_secs(3), "{first:?}");
    assert!(numbers.startup.max < 3000., "{numbers:?}");
    assert!(numbers.main.max < 3000., "{numbers:?}");
}

/// Every kind of time: the start of the process to the line.
#[test]
fn qa1_the_startup_is_the_time_to_the_project() {
    let fake = Fake::new(&WORKS.replace(
        "echo startup first-frame",
        "sleep 0.3; echo startup first-frame; sleep 0.3",
    ));
    let (numbers, _) = fake.measure(&METHOD);
    let numbers = numbers.unwrap();
    // Upper limits would depend on the load of the machine.
    assert!(numbers.startup.min >= 600., "{numbers:?}");
    assert!(
        numbers.main.min <= numbers.startup.min - 600.,
        "{numbers:?}"
    );
}

#[test]
fn qa1_an_application_that_crashes_fails_the_benchmark() {
    let fake = Fake::new("echo startup main; echo 'error: it is broken' >&2; exit 3");
    let error = fake.error(&METHOD);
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
    let limit = Duration::from_secs(4);
    let hangs = |script: &str, last: &str| {
        let fake = Fake::new(script);
        let began = Instant::now();
        let error = fake.error(&Method { limit, ..METHOD });
        let expected = format!(
            "the application did not show the project within 4 s (the last milestone: {last})"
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
        fake.error(&METHOD),
        "the application cannot show the project: project /no such: there is no such directory"
    );
    assert!(began.elapsed() < METHOD.limit, "it does not wait for it");
    assert_eq!(fake.launches().len(), 1, "nobody tries again");
}

/// Without it the time of the system cannot be told from the time of the application.
#[test]
fn qa1_a_report_without_its_beginning_fails_the_benchmark() {
    let fake = Fake::new(&WORKS.replace("echo startup main\n", ""));
    let error = fake.error(&METHOD);
    assert_eq!(
        error,
        "the application showed the project without `startup main`"
    );
}

#[test]
fn qa1_an_application_that_dies_while_its_memory_is_measured_fails_the_benchmark() {
    let fake = Fake::new(&WORKS.replace("exec sleep 60", "sleep 0.3; exit 7"));
    let method = Method {
        warm_ups: 0,
        startups: 0,
        settle: Duration::from_secs(2),
        ..METHOD
    };
    let error = fake.error(&method);
    assert_eq!(
        error,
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
    let (numbers, said) = fake.measure(&method);
    let numbers = numbers.unwrap();
    assert_eq!(numbers.repeated, 2);
    assert_eq!(numbers.window, "1440x900@2");
    assert_eq!(fake.launches().len(), 2 + 3 + 1 + MEASURE_THEMSELVES);
    assert!(said.iter().any(|said| said.contains("out of sight")));
    assert!(said.iter().any(|said| said.contains("not active")));
}

/// The memory of the application, not of the benchmark.
#[test]
fn qa1_the_memory_is_the_one_of_the_application() {
    let big = "exec /usr/bin/perl -e '$x = \"a\" x (200 << 20); sleep 60'";
    let fake = Fake::new(&WORKS.replace("exec sleep 60", big));
    let method = Method {
        settle: Duration::from_secs(2),
        ..METHOD
    };
    let (numbers, _) = fake.measure(&method);
    let numbers = numbers.unwrap();
    for size in [numbers.memory, numbers.without_graphics, numbers.peak] {
        assert!((200. ..900.).contains(&size.min), "{numbers:?}");
    }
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
    let (numbers, _) = fake.measure(&method);
    assert_eq!(numbers.unwrap().repeated, 4);
    assert_eq!(fake.launches().len(), 4 + 3 + 1 + MEASURE_THEMSELVES);
}

/// The user looked at something else while the memory was measured.
#[test]
fn qa1_a_window_that_goes_away_while_its_memory_is_measured_is_measured_again() {
    let fake = Fake::new(&format!(
        "case $(wc -l < \"$launches\") in\n\
         *1) echo startup main; echo startup content active 9x9@1; sleep 0.5; echo startup hidden; \
         exec sleep 60;;\n\
         esac\n{WORKS}"
    ));
    let method = Method {
        warm_ups: 0,
        settle: Duration::from_secs(2),
        ..METHOD
    };
    let launch_for_memory_only = Method {
        startups: 0,
        ..method.clone()
    };
    assert_eq!(fake.error(&launch_for_memory_only), "nothing was measured");
    let launches = fake.launches().len();
    assert_eq!(
        launches,
        2 + MEASURE_THEMSELVES,
        "the first one was repeated"
    );

    let always = Fake::new(
        "echo startup main; echo startup content active 9x9@1; sleep 0.5; echo startup hidden; \
         exec sleep 60",
    );
    let error = always.error(&Method {
        startups: 1,
        ..method
    });
    assert!(error.contains("out of sight"), "{error}");
    assert_eq!(always.launches().len(), 1 + 3);
}

#[test]
fn qa1_an_application_nobody_can_see_fails_the_benchmark() {
    for (line, why) in [
        ("startup hidden", "out of sight"),
        ("startup content inactive 9x9@1", "not active"),
    ] {
        let fake = Fake::new(&format!("echo startup main; echo {line}; exec sleep 60"));
        let error = fake.error(&METHOD);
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
    let (numbers, _) = fake.measure(&METHOD);
    assert_eq!(numbers.unwrap().window, "2x9@2 1x9@2");
}

#[test]
fn qa1_a_binary_that_is_not_there_is_named() {
    let application = Application {
        binary: Path::new("/no/such/webcyclone"),
        project: Path::new("/"),
        config: Path::new("/"),
    };
    let error = measure(&application, &METHOD, |_| {}).unwrap_err();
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
    assert_eq!(fake.error(&method), "nothing was measured");
}

/// The program itself: the trend is looked at before anything is started.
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
    let arguments = ["/no/such/binary", &path];
    let (code, errors) = run(&arguments);
    assert_eq!(code, Some(1));
    assert!(errors.starts_with("benchmark: cannot read"), "{errors}");
    fs::write(&trend, "something else\n").unwrap();
    let (code, errors) = run(&arguments);
    assert_eq!(code, Some(1));
    assert!(errors.contains("other columns"), "{errors}");
    for wrong in [&["--fast", "a", "b"][..], &[], &["a", "b", "c"]] {
        let (code, errors) = run(wrong);
        assert_eq!(code, Some(2));
        assert!(errors.starts_with("Usage:"), "{errors}");
    }
}
