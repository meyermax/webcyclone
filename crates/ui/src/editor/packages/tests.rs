//! The packages in the window (R26, RN-86, RN-87): what is marked in `package.json`, what fixes it, what is offered. How the
//! package manager runs is in `crates/app/tests/terminal/tools.rs`, with a terminal.

use rune::{Key, Runtime};
use webcyclone_core::api::diagnostics::Diagnostic;

use super::plugin::CHANGED;
use crate::{
    editor::language::{
        COMPLETE,
        tests::{answered, labels, press, put_caret, text},
    },
    testing::{TestProject, headless, open_file, press_keys, settle, until_open, wait_until},
    window::State,
};

const FILE: &str = r#"{
  "name": "shop",
  "dependencies": {
    "react": "~18.2.0",
    "vite": "^5.0.0",
    "zod": "^3.1.0"
  },
  "devDependencies": {
    "": ""
  }
}
"#;

fn installed(version: &str) -> String {
    format!("{{\"version\": \"{version}\"}}")
}

/// `react` is another version, `vite` is not there, `zod` is what the file says.
fn project() -> TestProject {
    TestProject::new()
        .file("package.json", FILE)
        .file("pnpm-lock.yaml", "")
        .file("node_modules/react/package.json", &installed("17.0.2"))
        .file("node_modules/zod/package.json", &installed("3.22.1"))
        .file(
            "node_modules/@types/node/package.json",
            &installed("20.1.0"),
        )
}

fn window(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
    rt
}

fn found(s: &State) -> Vec<Diagnostic> {
    let services = &s.project.as_ref().expect("a project").services;
    let published = services.diagnostics.of("package.json").into_iter();
    let all = published.flat_map(|published| published.diagnostics.to_vec());
    all.collect()
}

fn said(s: &State) -> Vec<String> {
    let found = found(s).into_iter();
    found.map(|problem| problem.message).collect()
}

fn is_offered(s: &State) -> bool {
    let cards = &s.shell.cards.notifications;
    cards.iter().any(|card| card.id == CHANGED)
}

fn fixes(rt: &Runtime<State>) -> Vec<String> {
    let pick = rt.state.editor.language.tools.pick();
    let rows = pick.map(|pick| pick.rows.iter().map(|(title, _)| title.clone()));
    rows.into_iter().flatten().collect()
}

/// The list at the caret, by its command: its keys are not the same on every system.
fn complete(rt: &mut Runtime<State>) {
    let runner = rt.state.project.as_ref().expect("a project").runner.clone();
    runner
        .execute_by_person(COMPLETE.into(), Vec::new())
        .expect("the command");
    settle(rt, 2);
    answered(rt);
}

/// RN-87, LG-110: a package that is not there is marked at its name, another version at the range; a fix takes the version
/// that is there. When all is as the file says, nothing is marked.
#[test]
fn r26_rn87_what_is_not_installed_is_marked() {
    let project = project();
    let mut rt = window(&project);
    open_file(&mut rt, "package.json");
    wait_until(&mut rt, "the marks", |s| found(s).len() == 2);
    assert_eq!(
        said(&rt.state),
        [
            "The installed version of react is 17.0.2",
            "Package vite is not installed"
        ]
    );
    let places: Vec<(u32, u32, u32)> = found(&rt.state)
        .iter()
        .map(|it| {
            (
                it.range.start.line,
                it.range.start.character,
                it.range.end.character,
            )
        })
        .collect();
    assert_eq!(places, [(3, 14, 21), (4, 5, 9)]);

    put_caret(&mut rt, FILE.find("18.2").unwrap());
    press_keys(&mut rt, "alt-enter");
    answered(&mut rt);
    let fixes = fixes(&rt);
    assert_eq!(
        fixes[..2],
        ["Run pnpm install", "Change to ~17.0.2"],
        "{fixes:?}"
    );
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    assert_eq!(text(&rt), FILE.replace("~18.2.0", "~17.0.2"));
    wait_until(&mut rt, "one mark", |s| found(s).len() == 1);

    // The package comes, whoever installs it.
    let project = project.file("node_modules/vite/package.json", &installed("5.4.0"));
    wait_until(&mut rt, "no marks", |s| found(s).is_empty());
    drop(project);
}

/// RN-86: the card is for a project that is trusted, once for the same difference, and goes when the packages are there.
#[test]
fn r26_rn86_the_install_is_offered() {
    let project = project();
    let mut rt = window(&project);
    settle(&mut rt, 60);
    assert!(!is_offered(&rt.state), "nothing is installed without trust");
    rt.state.project.as_ref().unwrap().trust.set(true);
    wait_until(&mut rt, "the card", is_offered);
    let card = &rt.state.shell.cards.notifications;
    let card = card.iter().find(|card| card.id == CHANGED).unwrap();
    assert_eq!(
        card.text,
        "The installed packages are not the ones of package.json"
    );
    let project = project
        .file("node_modules/react/package.json", &installed("18.2.7"))
        .file("node_modules/vite/package.json", &installed("5.4.0"));
    wait_until(&mut rt, "the card goes", |s| !is_offered(s));
    drop(project);
}

/// RN-87, without the registry: the names that are installed and not in the file yet, the versions that are there.
#[test]
fn r26_rn87_what_is_there_is_offered() {
    let project = project();
    let mut rt = window(&project);
    open_file(&mut rt, "package.json");
    let name = FILE.find("\"\": \"\"").unwrap() + 1;
    put_caret(&mut rt, name);
    complete(&mut rt);
    assert_eq!(labels(&rt), ["@types/node"], "the others are in the file");
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    assert!(text(&rt).contains("\"@types/node\": \"\""), "{}", text(&rt));
    let version = text(&rt).find("node\": \"").unwrap() + "node\": \"".len();
    put_caret(&mut rt, version);
    complete(&mut rt);
    assert_eq!(labels(&rt), ["^20.1.0", "~20.1.0", "20.1.0"]);
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    assert!(
        text(&rt).contains("\"@types/node\": \"^20.1.0\""),
        "{}",
        text(&rt)
    );
}

/// RN-87, LG-109: a package with a newer version, as the check of the day found it, has a fix that names the version; the
/// others have none.
#[test]
fn r26_rn87_the_latest_version_is_a_fix() {
    let project = project();
    let mut rt = window(&project);
    open_file(&mut rt, "package.json");
    let latest = [("zod", "4.1.0"), ("elsewhere", "9.0.0")];
    let latest = latest.map(|(name, version)| (name.to_owned(), version.to_owned()));
    let packages = &rt.state.project.as_ref().unwrap().packages;
    packages.learn_the_latest(latest.into());
    let update = "Update to the latest version, ^4.1.0";
    let fixes_at = |rt: &mut Runtime<State>, place: &str| {
        put_caret(rt, FILE.find(place).unwrap() + 1);
        press_keys(rt, "alt-enter");
        answered(rt);
        let fixes = fixes(rt);
        if !fixes.iter().any(|fix| fix == update) {
            press(rt, Key::Escape);
        }
        fixes
    };
    let of_another = fixes_at(&mut rt, "vite");
    assert!(
        !of_another.iter().any(|fix| fix == update),
        "{of_another:?}"
    );
    let of_it = fixes_at(&mut rt, "zod");
    assert_eq!(of_it[0], update, "{of_it:?}");
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    assert_eq!(text(&rt), FILE.replace("^3.1.0", "^4.1.0"));
}

/// N29, RN-87: with the check of the versions switched off the fix goes, though a check had found the version before.
#[cfg(unix)]
#[test]
fn n29_r26_the_versions_go_with_the_setting() {
    use std::{fs, os::unix::fs::PermissionsExt as _, time::Duration};

    use webcyclone_core::SettingsLayer;

    use crate::editor::language::package::latest::{Pace, SETTING};

    let directory = tempfile::tempdir().unwrap();
    let pnpm = directory.path().join("pnpm");
    let answer = r#"{"zod": {"current": "3.1.0", "latest": "4.1.0"}}"#;
    fs::write(&pnpm, format!("#!/bin/sh\necho '{answer}'\nexit 1\n")).unwrap();
    fs::set_permissions(&pnpm, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:/usr/bin:/bin", directory.path().display());
    let project = project().with_user_path(path);
    let mut rt = window(&project);
    rt.state.project.as_ref().unwrap().trust.set(true);
    rt.state.editor.parts.packages.pace = Some(Pace {
        first: Duration::ZERO,
        look: Duration::from_millis(5),
        every: Duration::from_secs(3600),
    });
    let is_known = |s: &State| s.editor.parts.packages.of("zod").is_some();
    wait_until(&mut rt, "the versions", is_known);
    open_file(&mut rt, "package.json");
    let offers = |rt: &mut Runtime<State>| {
        put_caret(rt, FILE.find("zod").unwrap() + 1);
        press_keys(rt, "alt-enter");
        answered(rt);
        let fixes = fixes(rt);
        press(rt, Key::Escape);
        settle(rt, 2);
        let mut fixes = fixes.iter();
        fixes.any(|fix| fix == "Update to the latest version, ^4.1.0")
    };
    assert!(offers(&mut rt));
    let settings = &rt.state.project.as_ref().unwrap().settings;
    let off = settings.set(SettingsLayer::User, SETTING, false);
    off.unwrap().detach();
    wait_until(&mut rt, "nothing is known", |s| !is_known(s));
    assert!(!offers(&mut rt));
}

/// The registry of the tests: a package manager in a directory of its own that writes down what it was asked and where.
#[cfg(unix)]
mod registry {
    use std::{
        fs,
        os::unix::fs::PermissionsExt as _,
        path::Path,
        time::{Duration, Instant},
    };

    use webcyclone_core::SettingsLayer;

    use super::*;
    use crate::editor::language::{
        package::latest::SETTING,
        sample::{Answers, SampleLanguage, item},
        tests::{caret, typed},
        tools::say,
    };

    const FOUND: &str = r#"[{"name": "zod", "version": "4.1.0", "description": "It is there"},
        {"name": "zod-to-json", "version": "3.2.0", "description": "Schemas of JSON"},
        {"name": "@types/zod", "version": "1.0.0"}]"#;
    const VERSIONS: &str =
        r#"{"versions": ["3.22.1", "4.0.0-beta.1", "4.1.0"], "dist-tags": {"latest": "4.1.0"}}"#;

    /// `answers` is what the shell does for a question whose first word is `$1`.
    fn manager(program: &str, answers: &str) -> tempfile::TempDir {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join(program);
        let asked = directory.path().join("asked").display().to_string();
        let script = format!(
            "#!/bin/sh\necho \"$npm_config_fetch_retries $(basename \"$PWD\") $@\" >> '{asked}'\n{answers}\n"
        );
        fs::write(&file, script).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        directory
    }

    fn says(answer: &str) -> String {
        format!("cat <<'END'\n{answer}\nEND")
    }

    /// What it was asked, without the name of the folder of the test.
    fn asked(manager: &tempfile::TempDir) -> Vec<String> {
        let asked = fs::read_to_string(manager.path().join("asked")).unwrap_or_default();
        asked.lines().map(str::to_owned).collect()
    }

    fn file(list: &str) -> String {
        format!("{{\n  \"name\": \"shop\",\n  \"dependencies\": {{\n    {list}\n  }}\n}}\n")
    }

    /// The caret goes where `|` is in the list of the packages.
    fn opened(
        list: &str,
        manager: &tempfile::TempDir,
        with: impl FnOnce(TestProject) -> TestProject,
    ) -> (TestProject, Runtime<State>) {
        let marked = file(list);
        let at = marked.find('|').expect("a caret");
        let project = TestProject::new()
            .file("package.json", &marked.replacen('|', "", 1))
            .with_user_path(format!("{}:/usr/bin:/bin", manager.path().display()));
        let project = with(project);
        let mut rt = window(&project);
        rt.state.project.as_ref().unwrap().trust.set(true);
        open_file(&mut rt, "package.json");
        put_caret(&mut rt, at);
        (project, rt)
    }

    /// The name of the folder of the project.
    fn root(rt: &Runtime<State>) -> String {
        let root = &rt.state.project.as_ref().unwrap().root;
        root.file_name().unwrap().to_string_lossy().into_owned()
    }

    /// The command as its keys run it, in the window.
    fn by_keys(rt: &mut Runtime<State>) {
        rt.update(|s, tx| crate::window::run_command(s, COMPLETE, Vec::new(), tx).unwrap());
        settle(rt, 2);
    }

    fn note(rt: &Runtime<State>) -> Option<&str> {
        rt.state.editor.language.tools.note()
    }

    /// What a manager does that says `answer` when the test lets it ([`lets`]), or after a while.
    fn when_let(own: &tempfile::TempDir, answer: &str) -> String {
        let go = own.path().join("go").display().to_string();
        format!(
            "i=0\nwhile [ ! -e '{go}' ] && [ $i -lt 1500 ]; do sleep 0.02; i=$((i+1)); done\n{answer}"
        )
    }

    fn lets(own: &tempfile::TempDir) {
        fs::write(own.path().join("go"), "").unwrap();
    }

    /// Another provider of the completions of JSON, asked after the packages that are installed; it keeps its answers back.
    fn held(rt: &Runtime<State>, answers: Answers) -> std::sync::Arc<SampleLanguage> {
        let other = SampleLanguage::new(answers);
        let registry = &rt.state.project.as_ref().unwrap().registry;
        other.register_for(registry, "json").expect("the provider");
        other.hold();
        other
    }

    /// RN-87: with the keys the list has the names of the registry behind the installed ones, without the ones of the file; a
    /// new name comes with its version. The question is one, with what was typed, where the packages are installed.
    #[test]
    fn r26_rn87_new_packages_are_found() {
        let pnpm = manager("pnpm", &says(FOUND));
        let (_project, mut rt) = opened(r#""@types/zod": "1", "zo|""#, &pnpm, |project| {
            project
                .file("pnpm-lock.yaml", "")
                .file("node_modules/zoo/package.json", &installed("1.0.0"))
        });
        by_keys(&mut rt);
        answered(&mut rt);
        assert_eq!(labels(&rt), ["zoo", "zod", "zod-to-json"]);
        assert_eq!(note(&rt), None);
        let root = root(&rt);
        assert_eq!(asked(&pnpm), [format!("0 {root} search --json zo")]);
        // The person goes on: the list is refined, nobody is asked again.
        typed(&mut rt, "d-");
        answered(&mut rt);
        assert_eq!(labels(&rt), ["zod-to-json"]);
        let details = rt.state.editor.language.chosen_details().unwrap();
        assert_eq!(details.documentation.as_deref(), Some("Schemas of JSON"));
        assert_eq!(asked(&pnpm).len(), 1);
        press(&mut rt, Key::Enter);
        answered(&mut rt);
        let expected = file(r#""@types/zod": "1", "zod-to-json": "^3.2.0""#);
        assert_eq!(text(&rt), expected);
        assert_eq!(caret(&rt), expected.find("3.2.0").unwrap() + 5);
        assert_eq!(asked(&pnpm).len(), 1);
    }

    /// RN-87: the versions of a package, behind the installed one; what is typed of a range stays its beginning.
    #[test]
    fn r26_rn87_the_versions_are_found() {
        let npm = manager("npm", &says(VERSIONS));
        let with = |project: TestProject| {
            project.file("node_modules/zod/package.json", &installed("3.22.1"))
        };
        let (_project, mut rt) = opened(r#""zod": "|""#, &npm, with);
        by_keys(&mut rt);
        answered(&mut rt);
        let all = [
            "^3.22.1",
            "~3.22.1",
            "3.22.1",
            "^4.1.0",
            "~4.1.0",
            "4.1.0",
            "^4.0.0-beta.1",
            "latest",
        ];
        assert_eq!(labels(&rt), all);
        press(&mut rt, Key::Escape);
        settle(&mut rt, 2);
        typed(&mut rt, "^4");
        by_keys(&mut rt);
        answered(&mut rt);
        assert_eq!(labels(&rt), ["^4.1.0", "^4.0.0-beta.1"]);
        // A dot is a part of a version: it takes nothing (E41).
        typed(&mut rt, ".1");
        assert_eq!(labels(&rt)[0], "^4.1.0");
        press(&mut rt, Key::Enter);
        answered(&mut rt);
        assert_eq!(text(&rt), file(r#""zod": "^4.1.0""#));
        let asked = asked(&npm);
        let asked: Vec<_> = asked.iter().map(|it| it.splitn(3, ' ').nth(2)).collect();
        assert_eq!(asked, [Some("view --json zod versions dist-tags"); 2]);
    }

    /// RN-87, SEC-2, AG-5: nobody is asked while a person types, by a plugin or an agent that runs the command, without trust,
    /// with the setting off, and for less than two letters.
    #[test]
    fn r26_sec2_the_registry_is_asked_only_by_the_keys() {
        let npm = manager("npm", &says(FOUND));
        let (_project, mut rt) = opened(r#""|""#, &npm, |project| project);
        typed(&mut rt, "z");
        answered(&mut rt);
        by_keys(&mut rt);
        answered(&mut rt);
        let two = "Type two letters of a name to look for it in the registry";
        assert_eq!(note(&rt), Some(two));
        typed(&mut rt, "od");
        answered(&mut rt);
        // As a plugin does.
        complete(&mut rt);
        webcyclone_core::for_agent(|| by_keys(&mut rt));
        answered(&mut rt);
        rt.state.project.as_ref().unwrap().trust.set(false);
        by_keys(&mut rt);
        answered(&mut rt);
        rt.state.project.as_ref().unwrap().trust.set(true);
        let set = |rt: &Runtime<State>, is_on: bool| {
            let settings = &rt.state.project.as_ref().unwrap().settings;
            let set = settings.set(SettingsLayer::User, SETTING, is_on);
            set.unwrap().detach();
        };
        set(&rt, false);
        by_keys(&mut rt);
        answered(&mut rt);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(asked(&npm), Vec::<String>::new());
        assert_eq!(labels(&rt), Vec::<String>::new());
        set(&rt, true);
        by_keys(&mut rt);
        answered(&mut rt);
        assert_eq!(asked(&npm).len(), 1);
        assert_eq!(labels(&rt), ["zod", "zod-to-json", "@types/zod"]);
    }

    /// RN-87: what a person is told when the registry has nothing, or did not answer; what is installed is offered anyway.
    #[test]
    fn r26_rn87_what_is_said_without_an_answer() {
        let error = |code: &str| {
            format!(
                "{}\nexit 1",
                says(&format!(r#"{{"error": {{"code": "{code}"}}}}"#))
            )
        };
        let search = |program: &'static str, lock: &'static str, answers: String| {
            (program, lock, answers, r#""zo|""#)
        };
        let of_yarn =
            "yarn cannot search for packages. Type the whole name, then complete its version";
        for ((program, lock, answers, list), said) in [
            (
                search("npm", "a", says("[]")),
                "npm finds no package with a name like zo",
            ),
            (
                search("npm", "a", error("ENOTFOUND")),
                "npm did not answer: ENOTFOUND",
            ),
            (
                search("npm", "a", error("E404")),
                "This registry has no search. Type the whole name, then complete the version",
            ),
            (search("npm", "a", "exit 1".into()), "npm did not answer"),
            (search("other", "a", String::new()), "npm was not found"),
            (search("yarn", "yarn.lock", String::new()), of_yarn),
            (
                search("bun", "bun.lock", String::new()),
                "bun is not asked for packages: only the installed ones are offered",
            ),
            (
                ("npm", "a", error("E404"), r#""zod": "|""#),
                "npm finds no versions of zod",
            ),
        ] {
            let manager = manager(program, &answers);
            let (_project, mut rt) = opened(list, &manager, |project| project.file(lock, ""));
            by_keys(&mut rt);
            answered(&mut rt);
            assert_eq!(note(&rt), Some(said));
            assert_eq!(labels(&rt), Vec::<String>::new(), "{said}");
        }
        // Over what is installed a failure is said, and that there is nothing more is not.
        for (answers, said) in [
            (says("[]"), None),
            (error("EAI_AGAIN"), Some("npm did not answer: EAI_AGAIN")),
        ] {
            let npm = manager("npm", &answers);
            let with = |project: TestProject| {
                project.file("node_modules/zoo/package.json", &installed("1.0.0"))
            };
            let (_project, mut rt) = opened(r#""zo|""#, &npm, with);
            by_keys(&mut rt);
            answered(&mut rt);
            assert_eq!(labels(&rt), ["zoo"]);
            assert_eq!(note(&rt), said);
        }
    }

    /// Whether the program with the number that a file has still runs.
    fn runs(number: &Path) -> bool {
        let number = fs::read_to_string(number).unwrap();
        let asked = std::process::Command::new("/bin/kill")
            .args(["-0", number.trim()])
            .output();
        asked.unwrap().status.success()
    }

    /// AR-4: while the registry is asked, what is installed is there and the person is told; Escape ends the question and the
    /// program, and nothing opens later.
    #[test]
    fn r26_ar4_a_slow_registry_is_not_waited_for() {
        let own = tempfile::tempdir().unwrap();
        let number = own.path().join("number");
        let slow = format!(
            "echo $$ > '{0}.new'; mv '{0}.new' '{0}'; exec sleep 60",
            number.display()
        );
        let npm = manager("npm", &slow);
        let with = |project: TestProject| {
            project.file("node_modules/zoo/package.json", &installed("1.0.0"))
        };
        let (_project, mut rt) = opened(r#""zo|""#, &npm, with);
        by_keys(&mut rt);
        wait_until(&mut rt, "the program and the list", |s| {
            number.is_file() && !s.editor.language.completion_labels().is_empty()
        });
        assert_eq!(labels(&rt), ["zoo"]);
        assert_eq!(note(&rt), Some("Looking in the registry…"));
        assert!(runs(&number));
        press(&mut rt, Key::Escape);
        settle(&mut rt, 2);
        assert!(!rt.state.editor.language.is_asking());
        assert_eq!(note(&rt), None);
        let began = Instant::now();
        while runs(&number) {
            assert!(began.elapsed() < Duration::from_secs(10), "it still runs");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// R26, RN-87: the registry may answer before a provider of the language does: its packages stay when that one has
    /// nothing, whose word begins elsewhere than the name of a package, and when it has something.
    #[test]
    fn r26_rn87_the_packages_stay_when_a_provider_answers_after_them() {
        for (list, of_the_other, of_both) in [
            (r#""@types/zo|""#, None, &["@types/zod"][..]),
            (
                r#""zo|""#,
                Some("zone"),
                &["zod", "zod-to-json", "@types/zod", "zone"],
            ),
        ] {
            let npm = manager("npm", &says(FOUND));
            let (_project, mut rt) = opened(list, &npm, |project| project);
            let other = held(
                &rt,
                Answers {
                    completion: of_the_other.into_iter().map(item).collect(),
                    ..Answers::default()
                },
            );
            by_keys(&mut rt);
            wait_until(&mut rt, "the packages", |s| {
                !s.editor.language.completion_labels().is_empty()
            });
            let of_the_registry: Vec<_> = of_both.iter().filter(|it| **it != "zone").collect();
            assert_eq!(labels(&rt).iter().collect::<Vec<_>>(), of_the_registry);
            other.release();
            answered(&mut rt);
            let (mut found, mut expected) = (labels(&rt), of_both.to_vec());
            found.sort_unstable();
            expected.sort_unstable();
            assert_eq!(found, expected, "{list}");
            assert_eq!(note(&rt), None);
        }
    }

    /// R26: that the registry has nothing waits for the other providers, and is not said of a name that is another one by then.
    #[test]
    fn r26_nothing_is_said_of_a_name_that_is_gone() {
        let nothing = "npm finds no package with a name like zo";
        for (more, said) in [("", Some(nothing)), ("d", None)] {
            let npm = manager("npm", &says("[]"));
            let (_project, mut rt) = opened(r#""zo|""#, &npm, |project| project);
            let other = held(&rt, Answers::default());
            by_keys(&mut rt);
            wait_until(&mut rt, "the answer of the registry", |s| {
                s.editor.language.tools.note().is_none()
            });
            typed(&mut rt, more);
            settle(&mut rt, 2);
            other.release();
            answered(&mut rt);
            assert_eq!(note(&rt), said, "zo{more}");
            assert_eq!(labels(&rt), Vec::<String>::new());
        }
    }

    /// R26: who left the name before the registry answered hears nothing of it: no list, no word that there is nothing or that
    /// it did not answer.
    #[test]
    fn r26_the_answer_for_a_place_that_was_left_is_not_shown() {
        for answer in [says(FOUND), says("[]"), "exit 1".to_owned()] {
            let own = tempfile::tempdir().unwrap();
            let npm = manager("npm", &when_let(&own, &answer));
            let (_project, mut rt) = opened(r#""vite": "5", "zo|""#, &npm, |project| project);
            by_keys(&mut rt);
            assert_eq!(note(&rt), Some("Looking in the registry…"));
            put_caret(&mut rt, 0);
            lets(&own);
            answered(&mut rt);
            assert_eq!(asked(&npm).len(), 1, "it was asked");
            assert_eq!(note(&rt), None, "{answer}");
            assert_eq!(labels(&rt), Vec::<String>::new());
        }
    }

    /// R26: with an installed package chosen nobody waits for the registry any more: no list opens over what was put, and
    /// the word that it is asked goes.
    #[test]
    fn r26_a_chosen_package_ends_the_question() {
        let own = tempfile::tempdir().unwrap();
        let found = r#"[{"name": "zoom", "version": "1.0.0"}]"#;
        let npm = manager("npm", &when_let(&own, &says(found)));
        let with = |project: TestProject| {
            project.file("node_modules/zoo/package.json", &installed("1.0.0"))
        };
        let (_project, mut rt) = opened(r#""zo|""#, &npm, with);
        by_keys(&mut rt);
        wait_until(&mut rt, "what is installed", |s| {
            s.editor.language.completion_labels() == ["zoo"]
        });
        press(&mut rt, Key::Enter);
        settle(&mut rt, 2);
        assert_eq!(text(&rt), file(r#""zoo""#));
        assert_eq!(note(&rt), None);
        lets(&own);
        answered(&mut rt);
        assert_eq!(labels(&rt), Vec::<String>::new());
        assert_eq!(note(&rt), None);
    }

    /// R26: what closes the popups at the caret, such as the menu of the text, ends the question, and the word that the registry
    /// is asked was one of them; what another tool said since is not the registry's to take away.
    #[test]
    fn r26_the_word_goes_with_the_question() {
        let own = tempfile::tempdir().unwrap();
        let npm = manager("npm", &when_let(&own, &says(FOUND)));
        let (_project, mut rt) = opened(r#""zo|""#, &npm, |project| project);
        for (said_since, left) in [(None, None), (Some("Another tool"), Some("Another tool"))] {
            by_keys(&mut rt);
            assert_eq!(note(&rt), Some("Looking in the registry…"));
            rt.update(|s, _| {
                if let Some(said) = said_since {
                    say(&mut s.editor, said.to_owned());
                }
                assert_eq!(s.editor.language.close(), said_since.is_none());
                assert!(!s.editor.language.is_asking());
            });
            assert_eq!(note(&rt), left);
        }
    }

    /// E41, RN-87: a dot goes on with a version that is typed: it does not take the installed one that is chosen.
    #[test]
    fn r26_e41_a_dot_goes_on_with_a_version() {
        let npm = manager("npm", &says(VERSIONS));
        let with = |project: TestProject| {
            project.file("node_modules/zod/package.json", &installed("3.22.1"))
        };
        let (_project, mut rt) = opened(r#""zod": "3|""#, &npm, with);
        complete(&mut rt);
        assert!(labels(&rt).contains(&"3.22.1".to_owned()));
        typed(&mut rt, ".2");
        assert_eq!(text(&rt), file(r#""zod": "3.2""#));
        assert!(labels(&rt).contains(&"3.22.1".to_owned()));
        assert_eq!(asked(&npm), Vec::<String>::new());
    }

    /// SEC-2: what a person types in a `package.json` of another project goes nowhere: that one has a manager and a registry
    /// of its own, and nobody trusted it here.
    #[test]
    fn r26_sec2_a_file_of_another_project_is_not_asked_for() {
        let npm = manager("npm", &says(FOUND));
        let another = tempfile::tempdir().unwrap();
        let other = another.path().canonicalize().unwrap().join("package.json");
        let list = file(r#""zo""#);
        fs::write(&other, &list).unwrap();
        let (_project, mut rt) = opened(r#""zo|""#, &npm, |project| project);
        open_file(&mut rt, &other.display().to_string());
        put_caret(&mut rt, list.find("zo\"").unwrap() + 2);
        by_keys(&mut rt);
        answered(&mut rt);
        assert_eq!(note(&rt), None);
        assert_eq!(asked(&npm), Vec::<String>::new());
        // The one of the project is asked for in the same window.
        open_file(&mut rt, "package.json");
        by_keys(&mut rt);
        answered(&mut rt);
        assert_eq!(asked(&npm).len(), 1);
    }

    /// R26: the file may be half typed on the disk too: who installs is known from what can be read of it, and from a folder
    /// of the workspace the manager of its root is asked, there.
    #[test]
    fn r26_a_half_typed_file_of_a_workspace() {
        let pnpm = manager("pnpm", &says(FOUND));
        let half_typed = "{\n  \"packageManager\": \"pnpm@12.1.0\",\n  \"dependencies\": {\n    \"zo\"\n  }\n}\n";
        let project = TestProject::new()
            .file("package.json", half_typed)
            .file("yarn.lock", "")
            .file("apps/shop/package.json", "{\"dependencies\": {\"zo\"}}")
            .with_user_path(format!("{}:/usr/bin:/bin", pnpm.path().display()));
        let mut rt = window(&project);
        rt.state.project.as_ref().unwrap().trust.set(true);
        open_file(&mut rt, "apps/shop/package.json");
        put_caret(&mut rt, "{\"dependencies\": {\"zo".len());
        by_keys(&mut rt);
        answered(&mut rt);
        assert_eq!(labels(&rt), ["zod", "zod-to-json", "@types/zod"]);
        let root = root(&rt);
        assert_eq!(asked(&pnpm), [format!("0 {root} search --json zo")]);
    }
}
