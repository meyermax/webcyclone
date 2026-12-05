//! What `--benchmark` does (QA-1): the numbers are only worth something if the editor gets what a user
//! would do. The test has no display: it draws the frames itself. With third-party plugins (stage 4,
//! docs/decisions/0083) their code runs on the threads of the host of plugins, so those tests let the executor wait
//! for them (`allow_parking`).

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use gpui_kit::{
    TestAppContext, VisualTestContext, WindowVisibility, component::highlighter::LanguageRegistry,
    test::TestWindowExt as _,
};
use webcyclone_app::{
    KeystrokeTimes, Measurement, Milestone, PluginCost, Scenario, Startup, VERSION_FILE, benchmark,
    benchmark_without_focus,
};
use webcyclone_core::api::search::SearchKind;
use webcyclone_plugin_host::lifecycle::GrantAsked;
use webcyclone_ui::search::{Tab, inspect};

use crate::support::{Profile, Running};

/// The empty line of its second half is between two declarations.
const SOURCE: &str = "const first = 1;\n\nconst second = {\n  third: 3,\n\n};\nconst last = 4;\n\n";
const TYPED: &str = "const total = prices.reduce((sum, price) => sum + price, 0);\n\
                     // the sum of all the prices, сумма всех цен\n";

struct Benchmark {
    running: Running,
    said: Rc<RefCell<Vec<Measurement>>>,
    milestones: Rc<RefCell<Vec<Milestone>>>,
    /// Third-party plugins work on threads of their own.
    has_plugins: bool,
}

fn start(text: &str, scenario: &str, cx: &TestAppContext) -> Benchmark {
    let profile = Profile::new();
    std::fs::write(profile.project().join("src/typed.ts"), text).unwrap();
    let startup = profile.startup();
    start_with(&profile, startup, scenario, cx)
}

fn start_with(
    profile: &Rc<Profile>,
    startup: Startup,
    scenario: &str,
    cx: &TestAppContext,
) -> Benchmark {
    let running = profile.start_with(startup, cx);
    running.update(|window, _| window.activate_window());
    running.settle();
    let said = Rc::new(RefCell::new(Vec::new()));
    let milestones = Rc::new(RefCell::new(Vec::new()));
    let scenario: Scenario = scenario.parse().unwrap();
    running.cx.borrow().update(|cx| {
        let (milestones, said) = (milestones.clone(), said.clone());
        benchmark(
            &running.app,
            scenario,
            move |milestone| milestones.borrow_mut().push(milestone),
            move |measurement| said.borrow_mut().push(measurement),
            cx,
        );
    });
    Benchmark {
        running,
        said,
        milestones,
        has_plugins: false,
    }
}

/// The engine, the converter and the grammars compiled once for the tests of a run.
fn plugin_cache() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")
}

/// The application with the third-party plugins `write` puts into the folder of the global plugins; what they ask
/// for is granted.
fn start_with_plugins(
    scenario: &str,
    write: impl FnOnce(&Profile),
    cx: &TestAppContext,
) -> Benchmark {
    let profile = Profile::new();
    std::fs::write(profile.project().join("src/typed.ts"), SOURCE).unwrap();
    write(&profile);
    let mut startup = profile.startup();
    startup.plugins.cache = Some(plugin_cache());
    startup.plugins.decision = Some(Arc::new(GrantAsked));
    let mut benchmark = start_with(&profile, startup, scenario, cx);
    benchmark.running.cx.borrow().executor().allow_parking();
    benchmark.has_plugins = true;
    benchmark
}

/// A small plugin of the benchmark, as `crates/app/benchmark/src/plugins.rs` writes it: `<id>.answer` writes a line
/// of its log, `<id>.version` shows `VERSION` of its module [`VERSION_FILE`].
fn write_small_plugin(folder: &Path, id: &str) {
    let plugin = folder.join(id);
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::create_dir_all(plugin.join("strings")).unwrap();
    let manifest = format!(
        "id = \"{id}\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\nimplementation = \"ts\"\n\n\
         [[command]]\nid = \"{id}.answer\"\ntitle-key = \"answer\"\n\n\
         [[command]]\nid = \"{id}.version\"\ntitle-key = \"version\"\n\n\
         [[notification]]\nid = \"{id}.version\"\nseverity = \"information\"\ntext-key = \"said\"\n"
    );
    std::fs::write(plugin.join("plugin.toml"), manifest).unwrap();
    let strings = "name = \"Small\"\nanswer = \"Answer\"\nversion = \"Version\"\nsaid = \"Small: %{version}.\"\n";
    std::fs::write(plugin.join("strings/en.toml"), strings).unwrap();
    std::fs::write(
        plugin.join(VERSION_FILE),
        "export const VERSION = \"version 0\";\n",
    )
    .unwrap();
    let main = format!(
        "import {{ notifications, type Plugin }} from \"webcyclone:plugin\";\n\
         import {{ VERSION }} from \"./version.ts\";\n\
         export default {{ commandHandler: {{ run(command: string): void {{\n  \
         if (command === \"{id}.version\") {{\n    \
         notifications.show(\"{id}.version\", [{{ name: \"version\", value: VERSION }}]);\n  }}\n}} }} }} satisfies Plugin;\n"
    );
    std::fs::write(plugin.join("src/main.ts"), main).unwrap();
}

fn cost(id: &str, state: &'static str, calls: u64) -> Measurement {
    Measurement::Plugin(PluginCost {
        id: id.into(),
        state,
        calls,
        errors: 0,
    })
}

impl Benchmark {
    /// What the display does: the callbacks of the frame, the frame, then the tasks of the main thread. With
    /// third-party plugins the clock of the test moves 1 ms a frame and the threads of the host get 5 ms of real time:
    /// the limits of their calls, which the core watches in that clock, are not over before the threads worked.
    fn frame(&self) {
        self.running.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.render_frame(cx);
        });
        let cx = self.running.cx.borrow();
        cx.run_until_parked();
        let step = if self.has_plugins { 1 } else { 8 };
        cx.executor().advance_clock(Duration::from_millis(step));
        cx.run_until_parked();
        if self.has_plugins {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The last thing it says. Many more frames than it takes.
    fn end(&self) -> Measurement {
        self.end_with(|| {})
    }

    /// The same, `meanwhile` before each frame; the threads of the host of plugins work between the frames, for at
    /// most three minutes: a debug build compiles the engine in seconds when other tests compile too.
    fn end_with(&self, meanwhile: impl Fn()) -> Measurement {
        let deadline = std::time::Instant::now() + Duration::from_secs(180);
        for frame in 0.. {
            if frame >= 3000 && (!self.has_plugins || std::time::Instant::now() > deadline) {
                break;
            }
            meanwhile();
            self.frame();
            let said = self.said.borrow();
            let ends = |said: &&Measurement| {
                matches!(
                    said,
                    Measurement::Done | Measurement::Disturbed | Measurement::Failed(_)
                )
            };
            if let Some(end) = said.last().filter(ends) {
                return end.clone();
            }
        }
        panic!("it does not end: {:?}", self.said.borrow());
    }

    fn text(&self) -> String {
        let tab = self.running.tab("src/typed.ts").expect("the file is open");
        let cx = self.running.cx.borrow();
        cx.read(|cx| tab.read(cx).editor().read(cx).value().to_string())
    }
}

#[gpui_kit::test]
fn qa1_typing_arrives_in_the_middle_of_the_file_and_every_keystroke_is_measured(
    cx: &mut TestAppContext,
) {
    let count = TYPED.chars().count();
    let scenario = format!("typing:{count}:src/typed.ts");
    let benchmark = start(SOURCE, &scenario, cx);
    assert_eq!(benchmark.end(), Measurement::Done);
    // The editor closes brackets itself and takes the typed ones instead of adding others.
    let typed = SOURCE.replace("third: 3,\n\n", &format!("third: 3,\n{TYPED}\n"));
    assert_eq!(benchmark.text(), typed);

    let said = benchmark.said.borrow();
    assert_eq!(said.len(), count + 1);
    for measurement in &said[..count] {
        let Measurement::Keystroke(times) = measurement else {
            panic!("{measurement:?}");
        };
        let KeystrokeTimes {
            queued,
            handled,
            drawn,
            shown,
        } = *times;
        assert!(
            handled > Duration::ZERO && drawn > Duration::ZERO,
            "{times:?}"
        );
        assert!(queued + handled + drawn <= shown, "{times:?}");
    }
    let milestones = benchmark.milestones.borrow();
    assert!(
        matches!(
            milestones[..],
            [Milestone::FirstFrame, Milestone::Content(_)]
        ),
        "{milestones:?}"
    );
}

#[gpui_kit::test]
fn qa1_an_empty_file_is_typed_in_too(cx: &mut TestAppContext) {
    let count = TYPED.chars().count();
    let benchmark = start("", &format!("typing:{count}:src/typed.ts"), cx);
    assert_eq!(benchmark.end(), Measurement::Done);
    assert_eq!(benchmark.text(), TYPED);
}

/// The frame with the text is the first one that has it; the colours come with it or later. Here a parse
/// ends between two frames, in the application it takes a while: when a file counts as highlighted is
/// tested in `webcyclone_app::benchmark`.
#[gpui_kit::test]
fn qa1_opening_is_measured_to_the_text_and_to_its_colours(cx: &mut TestAppContext) {
    let large = SOURCE.repeat(300 * 1024 / SOURCE.len());
    for text in [SOURCE, large.as_str()] {
        let benchmark = start(text, "open:src/typed.ts", cx);
        benchmark.frame();
        assert_eq!(*benchmark.said.borrow(), []);
        assert_eq!(benchmark.end(), Measurement::Done);
        let said = benchmark.said.borrow();
        let [
            Measurement::Text(text),
            Measurement::Highlighting(highlighting),
            Measurement::Done,
        ] = said[..]
        else {
            panic!("{said:?}");
        };
        assert!(text <= highlighting, "{said:?}");
        assert!(benchmark.running.messages().is_empty());
    }
}

/// NAV-6: the list of files once, then each search from the last key of the query to the first frame with
/// its files. The query is typed into Search Everywhere on the tab of files.
#[cfg_attr(not(feature = "builtin-search"), ignore = "needs the plugin search")]
#[gpui_kit::test]
fn nav6_a_search_is_measured_from_the_last_key_to_the_files_found(cx: &mut TestAppContext) {
    let benchmark = start(SOURCE, "search:typed", cx);
    assert_eq!(benchmark.end(), Measurement::Done);
    let said = benchmark.said.borrow();
    let lists = said
        .iter()
        .filter(|said| matches!(said, Measurement::List(_)));
    assert_eq!(lists.count(), 1, "{said:?}");
    let searches = said
        .iter()
        .filter(|said| matches!(said, Measurement::Search(_)));
    assert_eq!(searches.count(), 10, "{said:?}");
    assert!(
        matches!(said[0], Measurement::List(_)),
        "the list comes first"
    );
    let running = &benchmark.running;
    let cx = running.cx.borrow();
    let (tab, shown) = cx.read(|cx| {
        let main_window = &running.app.main_window;
        let tab = inspect::search_everywhere_tab(main_window, cx);
        let shown = inspect::search_everywhere_answered(main_window, SearchKind::Files, cx);
        (tab, shown)
    });
    assert_eq!(tab, Some(Tab::Files));
    assert_eq!(shown, Some(1), "src/typed.ts");
}

/// A query that no file has is not measured: it never shows files.
#[cfg_attr(not(feature = "builtin-search"), ignore = "needs the plugin search")]
#[gpui_kit::test]
fn nav6_a_search_without_files_fails_and_says_why(cx: &mut TestAppContext) {
    let benchmark = start(SOURCE, "search:zzz", cx);
    let Measurement::Failed(reason) = benchmark.end() else {
        panic!("{:?}", benchmark.said.borrow());
    };
    assert_eq!(reason, "Search Everywhere shows no files");
}

/// Frames of such a window come less often, so the numbers would be those of something else.
#[gpui_kit::test]
fn qa1_a_window_the_user_left_is_not_measured(cx: &mut TestAppContext) {
    for is_hidden in [false, true] {
        let benchmark = start(SOURCE, "typing:500:src/typed.ts", cx);
        for _ in 0..400 {
            benchmark.frame();
        }
        assert_eq!(*benchmark.said.borrow(), [], "it types");
        assert!(benchmark.text().len() > SOURCE.len());
        let cx = benchmark.running.cx.borrow();
        let window = benchmark.running.app.window;
        if is_hidden {
            cx.simulate_window_visibility_change(window, WindowVisibility::Hidden);
        } else {
            VisualTestContext::from_window(window, &cx).deactivate_window();
        }
        drop(cx);
        assert_eq!(benchmark.end(), Measurement::Disturbed);
        assert_eq!(benchmark.said.borrow().len(), 1, "no number");
    }
}

/// The benchmark parses these lines.
#[test]
fn qa1_a_measurement_is_one_line_of_words() {
    let micros = Duration::from_micros;
    let keystroke = KeystrokeTimes {
        queued: micros(15),
        handled: micros(140),
        drawn: micros(1275),
        shown: micros(5578),
    };
    for (measurement, line) in [
        (
            Measurement::Keystroke(keystroke),
            "benchmark keystroke 15 140 1275 5578",
        ),
        (Measurement::Text(micros(48_123)), "benchmark text 48123"),
        (
            Measurement::List(micros(1_200_300)),
            "benchmark list 1200300",
        ),
        (
            Measurement::Search(micros(31_337)),
            "benchmark search 31337",
        ),
        (
            Measurement::Highlighting(micros(552_000)),
            "benchmark highlighting 552000",
        ),
        (
            Measurement::Server(micros(2_500_000)),
            "benchmark server 2500000",
        ),
        (
            Measurement::CompletionList(692),
            "benchmark completion-list 692",
        ),
        (
            Measurement::Activation(micros(3550)),
            "benchmark activation 3550",
        ),
        (
            Measurement::Reload(micros(62_100)),
            "benchmark reload 62100",
        ),
        (
            Measurement::Plugin(PluginCost {
                id: "acme.endless".into(),
                state: "running",
                calls: 120,
                errors: 117,
            }),
            "benchmark plugin acme.endless running 120 117",
        ),
        (Measurement::Done, "benchmark done"),
        (Measurement::Disturbed, "benchmark disturbed"),
        (
            Measurement::Failed("the tab\nis gone".into()),
            "benchmark failed the tab\\nis gone",
        ),
    ] {
        assert_eq!(measurement.to_string(), line);
    }
}

// --- Third-party plugins (stage 4, docs/decisions/0083) ---

/// PL-3, PL-18: the plugins are registered before the scenario, none of their code ran; each command wakes its plugin
/// and its call is the number; afterwards each plugin says what it cost. The host made the engine and the converter
/// of WASM, which the report of the startup says; the typing without plugins above says nothing of WASM.
#[gpui_kit::test]
fn pl3_pl18_qa1_commands_wake_their_plugins_and_each_plugin_says_what_it_cost(
    cx: &mut TestAppContext,
) {
    let scenario = "plugins:2:wake:bench.plugin-01.answer,bench.plugin-02.answer";
    let benchmark = start_with_plugins(
        scenario,
        |profile| {
            for id in ["bench.plugin-01", "bench.plugin-02"] {
                write_small_plugin(&profile.plugins(), id);
            }
        },
        cx,
    );
    assert_eq!(benchmark.end(), Measurement::Done);
    let said = benchmark.said.borrow();
    let [
        Measurement::Activation(first),
        Measurement::Activation(second),
        ref first_cost,
        ref second_cost,
        Measurement::Done,
    ] = said[..]
    else {
        panic!("{said:?}");
    };
    assert!(
        first > Duration::ZERO && second > Duration::ZERO,
        "{said:?}"
    );
    assert_eq!(*first_cost, cost("bench.plugin-01", "running", 1));
    assert_eq!(*second_cost, cost("bench.plugin-02", "running", 1));
    drop(said);
    // The report looks at the host now and then.
    for _ in 0..200 {
        benchmark.frame();
    }
    let milestones = benchmark.milestones.borrow();
    for part in ["engine", "converter"] {
        assert!(
            milestones.contains(&Milestone::Wasm(part)),
            "{milestones:?}"
        );
    }
}

/// A plugin that is woken already would give the time of a call, not of its activation.
#[gpui_kit::test]
fn pl3_qa1_a_command_of_a_plugin_that_runs_is_not_an_activation(cx: &mut TestAppContext) {
    let scenario = "plugins:1:wake:bench.plugin-01.answer,bench.plugin-01.version";
    let benchmark = start_with_plugins(
        scenario,
        |profile| write_small_plugin(&profile.plugins(), "bench.plugin-01"),
        cx,
    );
    assert_eq!(
        benchmark.end(),
        Measurement::Failed(
            "the plugin bench.plugin-01 is running before its command bench.plugin-01.version: it would not be \
             woken by it"
                .into()
        )
    );
}

/// PL-21: each edit of the version of a draft is timed from its write to the first call that shows it, and the file
/// is what it was afterwards. The plugin is one of the trusted project: these tests tell the watcher of the project
/// what changed on the disk.
#[gpui_kit::test]
fn pl21_qa1_each_edit_of_a_draft_is_timed_to_its_new_behaviour(cx: &mut TestAppContext) {
    let id = "bench.plugin-01";
    let scenario = "plugins:1:reload:2:bench.plugin-01.version";
    let benchmark = start_with_plugins(
        scenario,
        |profile| write_small_plugin(&profile.project().join(".webcyclone/plugins"), id),
        cx,
    );
    benchmark.running.app.trust.set(true);
    let file = benchmark
        .running
        .project()
        .join(".webcyclone/plugins")
        .join(id)
        .join(VERSION_FILE);
    let original = std::fs::read_to_string(&file).unwrap();
    let watcher = benchmark.running.app.watcher.clone();
    let end = benchmark.end_with(|| watcher.saw(&file, false));
    assert_eq!(end, Measurement::Done, "{:?}", benchmark.said.borrow());
    let said = benchmark.said.borrow();
    let [
        Measurement::Reload(first),
        Measurement::Reload(second),
        ref plugin,
        Measurement::Done,
    ] = said[..]
    else {
        panic!("{said:?}");
    };
    assert!(first > Duration::ZERO && second > Duration::ZERO);
    let Measurement::Plugin(plugin) = plugin else {
        panic!("{said:?}");
    };
    assert_eq!((plugin.id.as_str(), plugin.state), (id, "running"));
    let notifications = benchmark.running.app.services.notifications.history("en");
    let texts: Vec<&str> = notifications
        .iter()
        .map(|shown| shown.text.as_str())
        .collect();
    for version in [
        "Small: version 0.",
        "Small: version 1 of 2.",
        "Small: version 2 of 2.",
    ] {
        assert!(texts.contains(&version), "{texts:?}");
    }
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        original,
        "put back"
    );
}

/// PL-11: a file of a language of a plugin is highlighted once the grammar of the plugin coloured it, in WASM.
#[gpui_kit::test]
fn pl11_qa1_opening_a_file_of_a_language_of_a_plugin_waits_for_its_colours(
    cx: &mut TestAppContext,
) {
    let benchmark = start_with_plugins(
        "plugins:1:open:src/lines.jsonl",
        |profile| {
            let lines = "{\"id\": 1, \"ok\": true}\n".repeat(100);
            std::fs::write(profile.project().join("src/lines.jsonl"), lines).unwrap();
            let plugin = profile.plugins().join("acme.lines");
            std::fs::create_dir_all(plugin.join("grammar")).unwrap();
            std::fs::create_dir_all(plugin.join("strings")).unwrap();
            let module = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../plugin_host/tests/grammars/json.wasm");
            std::fs::copy(module, plugin.join("grammar/json.wasm")).unwrap();
            let json = LanguageRegistry::singleton().language("json").unwrap();
            std::fs::write(
                plugin.join("grammar/highlights.scm"),
                json.highlights.as_ref(),
            )
            .unwrap();
            let manifest = "id = \"acme.lines\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\n\
                [[language]]\nid = \"jsonl\"\nname-key = \"name\"\nextensions = [\"jsonl\"]\n\
                grammar = { module = \"grammar/json.wasm\", highlights = \"grammar/highlights.scm\" }\n";
            std::fs::write(plugin.join("plugin.toml"), manifest).unwrap();
            std::fs::write(plugin.join("strings/en.toml"), "name = \"Lines\"\n").unwrap();
        },
        cx,
    );
    assert_eq!(benchmark.end(), Measurement::Done);
    let said = benchmark.said.borrow();
    let [
        Measurement::Text(text),
        Measurement::Highlighting(highlighting),
        Measurement::Plugin(ref plugin),
        Measurement::Done,
    ] = said[..]
    else {
        panic!("{said:?}");
    };
    assert!(text <= highlighting, "{said:?}");
    assert_eq!(
        (plugin.id.as_str(), plugin.state),
        ("acme.lines", "registered")
    );
    // The report looks at the host now and then.
    for _ in 0..200 {
        benchmark.frame();
    }
    let milestones = benchmark.milestones.borrow();
    assert!(
        milestones.contains(&Milestone::Wasm("grammar")),
        "{milestones:?}"
    );
    assert!(
        !milestones.contains(&Milestone::Wasm("engine")),
        "the plugin has no code: {milestones:?}"
    );
}

/// docs/decisions/0083: in the window of a process that does not take the focus no frame comes from the display, so the
/// measurement draws each one itself; the window is neither active nor drawn by the test, and every keystroke has its
/// frame. A search waits for frames of the display: it is not measured so.
#[gpui_kit::test]
fn qa1_without_the_focus_every_frame_is_drawn_on_purpose(cx: &mut TestAppContext) {
    let count = TYPED.chars().count();
    for (scenario, ends) in [
        (format!("typing:{count}:src/typed.ts"), Measurement::Done),
        ("open:src/typed.ts".to_owned(), Measurement::Done),
        (
            "search:typed".to_owned(),
            Measurement::Failed("the search is measured with the display only".into()),
        ),
    ] {
        let profile = Profile::new();
        std::fs::write(profile.project().join("src/typed.ts"), SOURCE).unwrap();
        let running = profile.start(cx);
        let said = Rc::new(RefCell::new(Vec::new()));
        running.cx.borrow().update(|cx| {
            let said = said.clone();
            let scenario: Scenario = scenario.parse().unwrap();
            benchmark_without_focus(
                &running.app,
                scenario,
                move |it| said.borrow_mut().push(it),
                cx,
            );
        });
        for _ in 0..3000 {
            if said.borrow().last().is_some_and(|last| *last == ends) {
                break;
            }
            let cx = running.cx.borrow();
            cx.run_until_parked();
            cx.executor().advance_clock(Duration::from_millis(8));
        }
        let said = said.borrow();
        assert_eq!(said.last(), Some(&ends), "{scenario}: {said:?}");
        if scenario.starts_with("typing:") {
            assert_eq!(said.len(), count + 1);
            for measurement in &said[..count] {
                let Measurement::Keystroke(times) = measurement else {
                    panic!("{measurement:?}");
                };
                assert!(times.drawn > Duration::ZERO, "{times:?}");
                assert!(
                    times.queued + times.handled + times.drawn <= times.shown,
                    "{times:?}"
                );
            }
        }
    }
}
