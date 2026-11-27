//! What the numbers depend on besides the application: the machine, its power and its load. And whether
//! there is a screen at all.

use std::{path::Path, process::Command};

use crate::trend;

/// Where and when the numbers were taken.
#[derive(Clone, Debug, PartialEq)]
pub struct Conditions {
    /// Local time with the offset.
    pub date: String,
    /// With `+` when the tree has changes on top of it.
    pub commit: String,
    pub machine: String,
    pub system: String,
    pub power: String,
    /// The load average over a minute. The build that went before is in it.
    pub load: String,
    /// How much of the processor was idle right before the measurement, in percent.
    pub idle: String,
    /// Why the numbers may be those of a busy machine, with when that was seen; empty for a quiet one.
    pub busy: Vec<String>,
}

/// A processor idle less than this is busy: a quiet one with the usual programs of a user is idle 95 %
/// of the time or more; one build of another workspace takes it below 50 % (docs/decisions/0034).
pub const IDLE_AT_LEAST: f64 = 90.;

impl Conditions {
    pub fn now(repository: &Path) -> Result<Self, String> {
        let model = output("/usr/sbin/sysctl", &["-n", "hw.model"])?;
        let processor = output("/usr/sbin/sysctl", &["-n", "machdep.cpu.brand_string"])?;
        let system = output("/usr/bin/sw_vers", &["-productVersion"])?;
        let battery = output("/usr/bin/pmset", &["-g", "batt"])?;
        let settings = output("/usr/bin/pmset", &["-g"])?;
        let load = output("/usr/sbin/sysctl", &["-n", "vm.loadavg"])?;
        let usage = output("/usr/bin/top", &["-l", "2", "-n", "0", "-s", "1"])?;
        let power = power(&battery, &settings)?;
        let idle = idle(&usage)?;
        let busy = busy(&power, &idle, "before the run");
        Ok(Self {
            date: output("/bin/date", &["+%Y-%m-%dT%H:%M:%S%z"])?
                .trim()
                .into(),
            commit: commit(repository)?,
            machine: format!("{}, {}", model.trim(), processor.trim()),
            system: format!("macOS {}", system.trim()),
            power,
            load: load_average(&load)?,
            idle,
            busy,
        })
    }

    /// Looks at the machine again, before `what`: what makes it busy now is added.
    pub fn look_again(&mut self, what: &str) -> Result<(), String> {
        let battery = output("/usr/bin/pmset", &["-g", "batt"])?;
        let settings = output("/usr/bin/pmset", &["-g"])?;
        let usage = output("/usr/bin/top", &["-l", "2", "-n", "0", "-s", "1"])?;
        let busy = busy(&power(&battery, &settings)?, &idle(&usage)?, what);
        self.busy.extend(busy);
        Ok(())
    }
}

/// What makes the numbers those of a busy machine: the battery, the low power mode, a processor that is
/// not idle. `when` ends each reason.
fn busy(power: &str, idle: &str, when: &str) -> Vec<String> {
    let mut reasons = Vec::new();
    if !power.starts_with("AC Power") {
        reasons.push(format!("{power} {when}"));
    } else if power.contains("low power mode") {
        reasons.push(format!("low power mode {when}"));
    }
    if idle.parse::<f64>().is_ok_and(|idle| idle < IDLE_AT_LEAST) {
        reasons.push(format!("the processor was idle {idle} % {when}"));
    }
    reasons
}

fn commit(repository: &Path) -> Result<String, String> {
    let commit = git(repository, &["rev-parse", "--short=7", "HEAD"])?;
    // The trend changes with every run, which says nothing about the code.
    let trend = format!(":(top,exclude){}", trend::FILE);
    let changes = git(repository, &["status", "--porcelain", "--", ":/", &trend])?;
    let mark = if changes.trim().is_empty() { "" } else { "+" };
    Ok(format!("{}{mark}", commit.trim()))
}

/// From `pmset -g batt` and `pmset -g`, such as `AC Power, high power mode`.
fn power(battery: &str, settings: &str) -> Result<String, String> {
    let source = battery.split('\'').nth(1);
    let source = source.ok_or_else(|| format!("no source of power in: {battery}"))?;
    let value = |name: &str| {
        let mut lines = settings.lines();
        lines.find_map(|line| line.trim().strip_prefix(name)?.split_whitespace().next())
    };
    // Older systems and machines without the high mode have the second name.
    let mode = match value("powermode ").or_else(|| value("lowpowermode ")) {
        Some("0") => "automatic mode".into(),
        Some("1") => "low power mode".into(),
        Some("2") => "high power mode".into(),
        Some(other) => format!("mode {other}"),
        None => "mode unknown".into(),
    };
    Ok(format!("{source}, {mode}"))
}

/// From `sysctl -n vm.loadavg`, such as `{ 8.98 22.62 53.13 }`.
fn load_average(text: &str) -> Result<String, String> {
    let mut numbers = text.split_whitespace().skip(1);
    match numbers.next().and_then(|load| load.parse::<f64>().ok()) {
        Some(load) => Ok(format!("{load:.1}")),
        None => Err(format!("no load average in: {text}")),
    }
}

/// From `top -l 2`: the first sample is an average since the system started.
fn idle(text: &str) -> Result<String, String> {
    let line = text.lines().rfind(|line| line.starts_with("CPU usage:"));
    let idle = line.and_then(|line| line.split_whitespace().rev().nth(1)?.strip_suffix('%'));
    match idle.and_then(|idle| idle.parse::<f64>().ok()) {
        Some(idle) => Ok(format!("{idle:.0}")),
        None => Err(format!("no use of the processor in: {text}")),
    }
}

/// An error that says what to do if a window of this user would not be seen.
pub fn check_screen() -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Err("the benchmark works on macOS only so far".into());
    }
    let root = output("/usr/sbin/ioreg", &["-n", "Root", "-d", "1", "-w", "0"])?;
    let user = output("/usr/bin/id", &["-u"])?;
    screen_problem(&root, user.trim()).map_or(Ok(()), |problem| {
        Err(format!(
            "{problem}. The benchmark opens windows: run it in a graphical session of this user, with \
             the screen unlocked"
        ))
    })
}

/// From the root of the registry of devices: the sessions the window server has.
fn screen_problem(root: &str, user: &str) -> Option<&'static str> {
    let value = |name: &str| {
        let line = root.lines().find(|line| line.contains(name));
        line.and_then(|line| line.split_once(" = "))
            .map(|(_, value)| value)
    };
    let sessions = value("\"IOConsoleUsers\"").unwrap_or_default();
    let id = format!("\"kCGSSessionUserIDKey\"={user}");
    let session = sessions
        .split('}')
        .find(|session| session.split([',', '{']).any(|entry| entry == id));
    let has = |entry: &str| session.is_some_and(|session| session.contains(entry));
    if !has("\"kCGSSessionOnConsoleKey\"=Yes") {
        return Some("there is no graphical session");
    }
    if has("\"CGSSessionScreenIsLocked\"=Yes") || value("\"IOConsoleLocked\"") == Some("Yes") {
        return Some("the screen is locked");
    }
    None
}

fn git(repository: &Path, arguments: &[&str]) -> Result<String, String> {
    let repository = repository.display().to_string();
    let arguments = [&["-C", repository.as_str()], arguments].concat();
    output("git", &arguments)
}

/// What a program prints; its failure is an error.
pub(crate) fn output(program: &str, arguments: &[&str]) -> Result<String, String> {
    let name = || format!("{program} {}", arguments.join(" "));
    let output = Command::new(program)
        .args(arguments)
        .output()
        .map_err(|error| format!("cannot run {}: {error}", name()))?;
    if !output.status.success() {
        let errors = String::from_utf8_lossy(&output.stderr);
        return Err(format!("{} failed: {}", name(), errors.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SESSION: &str = r#"      "IOConsoleLocked" = No
      "IOConsoleUsers" = ({"kCGSSessionOnConsoleKey"=Yes,"kCGSSessionUserNameKey"="max","kCGSSessionUserIDKey"=502})
"#;

    #[test]
    fn qa1_a_session_on_the_console_is_a_screen() {
        assert_eq!(screen_problem(SESSION, "502"), None);
    }

    #[test]
    fn qa1_without_a_screen_the_problem_is_named() {
        let no_session = Some("there is no graphical session");
        let locked = Some("the screen is locked");
        let replaced = |from: &str, to: &str| {
            assert!(SESSION.contains(from));
            SESSION.replace(from, to)
        };
        for (root, problem) in [
            // Over ssh, nobody is logged in.
            (r#""IOConsoleUsers" = ()"#.to_owned(), no_session),
            (String::new(), no_session),
            // The window of login: its user is not we.
            (replaced("=502", "=88"), no_session),
            (replaced("=502", "=5020"), no_session),
            // Another user has the console now.
            (
                replaced("OnConsoleKey\"=Yes", "OnConsoleKey\"=No"),
                no_session,
            ),
            (
                replaced("\"=502}", "\"=502,\"CGSSessionScreenIsLocked\"=Yes}"),
                locked,
            ),
            (replaced("Locked\" = No", "Locked\" = Yes"), locked),
        ] {
            assert_eq!(screen_problem(&root, "502"), problem, "{root}");
        }
        let two = replaced(
            "({",
            "({\"kCGSSessionOnConsoleKey\"=No,\"kCGSSessionUserIDKey\"=502},{\"x\"=1,",
        );
        let two = two.replace("UserIDKey\"=502})", "UserIDKey\"=503})");
        assert_eq!(screen_problem(&two, "502"), no_session, "{two}");
        assert_eq!(screen_problem(&two, "503"), None, "{two}");
    }

    #[test]
    fn qa1_the_conditions_are_read_from_the_tools_of_the_system() {
        let battery = "Now drawing from 'AC Power'\n -InternalBattery-0 100%; charged\n";
        let settings = " standby 1\n powermode            2\n womp 1\n";
        for (settings, power_is) in [
            (settings.to_owned(), "AC Power, high power mode"),
            (settings.replace('2', "0"), "AC Power, automatic mode"),
            (settings.replace('2', "1"), "AC Power, low power mode"),
            (
                settings
                    .replace("powermode", "lowpowermode")
                    .replace('2', "1"),
                "AC Power, low power mode",
            ),
            (String::new(), "AC Power, mode unknown"),
        ] {
            assert_eq!(power(battery, &settings).unwrap(), power_is);
        }
        assert!(power("", "").is_err());

        assert_eq!(load_average("{ 8.98 22.62 53.13 }\n").unwrap(), "9.0");
        assert!(load_average("").is_err());

        let usage = "CPU usage: 1.0% user, 1.0% sys, 98.0% idle \nNetworks: x\n\
                     CPU usage: 10.57% user, 10.57% sys, 78.85% idle \nNetworks: x\n";
        assert_eq!(idle(usage).unwrap(), "79");
        assert!(idle("").is_err());
    }

    /// The person who reads the row decides whether the run counts; the row says why it may not.
    #[test]
    fn qa1_a_busy_machine_is_named_with_the_reason() {
        let quiet = "AC Power, high power mode";
        assert_eq!(busy(quiet, "97", "before the run"), Vec::<String>::new());
        assert_eq!(
            busy("AC Power, automatic mode", "90", "x"),
            Vec::<String>::new()
        );
        assert_eq!(
            busy("Battery Power, high power mode", "97", "before the search"),
            ["Battery Power, high power mode before the search"]
        );
        assert_eq!(
            busy("AC Power, low power mode", "89", "before the run"),
            [
                "low power mode before the run",
                "the processor was idle 89 % before the run"
            ]
        );
    }

    #[test]
    fn qa1_the_commit_is_marked_when_the_code_is_not_what_was_committed() {
        let repository = tempfile::tempdir().unwrap();
        let path = repository.path();
        let run = |arguments: &[&str]| git(path, arguments).unwrap();
        run(&["init", "--quiet"]);
        std::fs::create_dir_all(path.join("docs/benchmarks")).unwrap();
        std::fs::write(path.join(trend::FILE), "1\n").unwrap();
        std::fs::write(path.join("code.rs"), "1\n").unwrap();
        run(&["add", "."]);
        let identity = ["-c", "user.name=test", "-c", "user.email=test@localhost"];
        let options = [
            "commit",
            "--quiet",
            "--no-verify",
            "--no-gpg-sign",
            "-m",
            "1",
        ];
        run(&[&identity[..], &options].concat());
        let id = run(&["rev-parse", "HEAD"]);
        assert_eq!(commit(path), Ok(id[..7].to_owned()));

        std::fs::write(path.join(trend::FILE), "2\n").unwrap();
        assert_eq!(commit(path), Ok(id[..7].to_owned()), "a row of the trend");
        for (name, text) in [("new.rs", "1\n"), ("code.rs", "2\n")] {
            std::fs::write(path.join(name), text).unwrap();
            assert_eq!(commit(path), Ok(format!("{}+", &id[..7])), "{name}");
            run(&["checkout", "--quiet", "--", "code.rs"]);
            let _ = std::fs::remove_file(path.join("new.rs"));
        }
        // From a directory of the repository.
        assert_eq!(commit(&path.join("docs")), Ok(id[..7].to_owned()));
        assert!(commit(Path::new("/")).is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn qa1_the_conditions_of_this_machine_are_read() {
        let conditions = Conditions::now(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert_eq!(conditions.date.len(), "2026-11-24T17:00:00+0500".len());
        assert!(conditions.system.starts_with("macOS "), "{conditions:?}");
        assert!(conditions.power.contains(" mode"), "{conditions:?}");
    }

    #[test]
    fn qa1_a_tool_that_fails_is_an_error() {
        let error = output("/bin/sh", &["-c", "echo broken >&2; exit 3"]).unwrap_err();
        assert!(error.ends_with("failed: broken"), "{error}");
        assert!(output("/no/such/tool", &[]).is_err());
        assert_eq!(output("/bin/sh", &["-c", "echo ok"]).unwrap(), "ok\n");
    }
}
