//! The launches of one run: the numbers of stage 1 (`docs/decisions/0014`), of the editor
//! (`docs/decisions/0023`), of decision 2 of the plan of stage 2 (`docs/decisions/0034`), of stage 3
//! (`docs/decisions/0061`) and of the third-party plugins of stage 4 (`docs/decisions/0083`). Each kind of
//! number is a method of [`Launcher`]; [`measure`] takes them all in the order of the trend.

use std::{fmt::Write as _, thread, time::Duration};

use crate::{
    application::{
        Application, Keystroke, Measured, OUT_OF_FOCUS, OUT_OF_SIGHT, Outcome, PluginCost, Running,
        Shown,
    },
    large_project::{FILES, QUERIES},
    memory::Memory,
    numbers::{Percentiles, Summary},
    plugins,
    reference::{self, FILE_OF_5K_LINES},
    source::{self, SourceFile},
};

/// Typing in a file. A scenario more is an element more at the end: the trend gets its columns at the end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypingScenario {
    pub name: &'static str,
    pub file: SourceFile,
    /// In the reference project, once its language server answers; otherwise in the project of stage 1,
    /// where no server runs.
    pub with_server: bool,
    /// What else goes on meanwhile (stage 3).
    pub around: Around,
}

/// What goes on around the editor while it is typed into (the measures of stage 3, docs/decisions/0061).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Around {
    Nothing,
    /// In the repository of 50 thousand commits: the window Git shows its log, and a file of the repository
    /// changes on the disk again and again, so the status is read again while the keys are typed.
    Repository,
    /// `yes` writes into a tab of the terminal, which is shown under the editor.
    Yes,
    /// `cat` of [`STREAM_FILE`] again and again, the same way.
    Cat,
    /// The plugin of the tests that loops for ever at each change of a document is registered; the edits wake it,
    /// and its limit stops each of its calls (stage 4, docs/decisions/0083).
    LoopingPlugin,
    /// The file is of the language of a plugin whose grammar colours it from WASM; the plugin is registered first.
    GrammarPlugin,
}

/// The file of `Around::Cat`, relative to the project: beside it, not one of its files.
pub const STREAM_FILE: &str = "../stream.txt";

/// The scenarios of stage 3 (docs/decisions/0061): typing in a file of 5 thousand lines with a large repository
/// read meanwhile and with a stream in the terminal. Columns of their own at the end of the trend.
pub const STAGE_3_TYPING: [TypingScenario; 3] = [
    TypingScenario {
        name: "5k lines in a repository of 50k commits",
        file: source::MEDIUM,
        with_server: false,
        around: Around::Repository,
    },
    TypingScenario {
        name: "5k lines with yes in the terminal",
        file: source::MEDIUM,
        with_server: false,
        around: Around::Yes,
    },
    TypingScenario {
        name: "5k lines with cat in the terminal",
        file: source::MEDIUM,
        with_server: false,
        around: Around::Cat,
    },
];

/// The scenarios of stage 4 (docs/decisions/0083): typing while a plugin loops at each edit and, next to it, the same
/// without it; typing in a file of a language of a plugin with a grammar. Columns of their own at the end of the trend.
pub const STAGE_4_TYPING: [TypingScenario; 3] = [
    TypingScenario {
        name: "5k lines with a plugin that loops at each edit",
        file: source::MEDIUM,
        with_server: false,
        around: Around::LoopingPlugin,
    },
    TypingScenario {
        name: "5k lines next to it, without the plugin",
        file: source::MEDIUM,
        with_server: false,
        around: Around::Nothing,
    },
    TypingScenario {
        name: "10k lines of a language of a plugin with a grammar",
        file: source::LINES,
        with_server: false,
        around: Around::GrammarPlugin,
    },
];

pub const TYPING: [TypingScenario; 6] = [
    TypingScenario {
        name: "empty file",
        file: source::EMPTY,
        with_server: false,
        around: Around::Nothing,
    },
    TypingScenario {
        name: "5k lines",
        file: source::MEDIUM,
        with_server: false,
        around: Around::Nothing,
    },
    TypingScenario {
        name: "100k lines",
        file: source::LARGE,
        with_server: false,
        around: Around::Nothing,
    },
    TypingScenario {
        name: "empty file with the server",
        file: source::EMPTY,
        with_server: true,
        around: Around::Nothing,
    },
    TypingScenario {
        name: "5k lines with the server",
        file: source::MEDIUM,
        with_server: true,
        around: Around::Nothing,
    },
    TypingScenario {
        name: "100k lines with the server",
        file: source::LARGE,
        with_server: true,
        around: Around::Nothing,
    },
];

impl TypingScenario {
    /// What the application is asked to do.
    pub fn scenario(&self, keystrokes: usize) -> String {
        if self.with_server {
            let path = reference::path_of(self.file);
            return format!("server:typing:{keystrokes}:{path}");
        }
        let typing = format!("typing:{keystrokes}:{}", self.file.path);
        match self.around {
            Around::Nothing => typing,
            Around::Repository => format!("git:{typing}"),
            Around::Yes => format!("stream:yes:{typing}"),
            Around::Cat => format!("stream:cat:{STREAM_FILE}:{typing}"),
            Around::LoopingPlugin | Around::GrammarPlugin => plugins::registered(1, &typing),
        }
    }
}

/// How many launches and how long the pauses are.
#[derive(Clone, Debug, PartialEq)]
pub struct Method {
    /// Launches that are not counted: the system checks a new binary and fills its caches.
    pub warm_ups: usize,
    pub startups: usize,
    pub memory_launches: usize,
    /// In each scenario of typing.
    pub keystrokes: usize,
    /// Launches that open the large file.
    pub opens: usize,
    /// From the project on the screen to the first look at the memory.
    pub settle: Duration,
    /// Between the looks at the memory of one launch; their median counts.
    pub memory_pause: Duration,
    /// An application that did not show the project by then does not work.
    pub limit: Duration,
    /// The same for one that measures itself. Besides that, a keystroke takes [`Self::LONG_KEYSTROKE`].
    pub measuring_limit: Duration,
    /// How long the language server may take to answer for the first time, besides that.
    pub server_limit: Duration,
    /// How many times a launch is tried when its window is hidden or not active.
    pub attempts: usize,
    /// How long the application runs after the project is shown and before it is ended, and how long it
    /// is quiet between launches.
    pub pause: Duration,
    /// Searches of Search Everywhere, each in launches of its own.
    pub queries: &'static [&'static str],
    pub search_launches: usize,
    /// Of the large project: all of them, or the first ones for a quick run.
    pub large_project_files: usize,
    /// Launches for the first activation of a plugin after the start, with the compiled engine and without it.
    pub activations: usize,
    /// Edits of the source of a draft in the launch that reloads it.
    pub edits: usize,
}

const ALL_QUERIES: [&str; 3] = [QUERIES[0].0, QUERIES[1].0, QUERIES[2].0];

impl Method {
    /// The numbers of the trend are taken in this way.
    pub const TREND: Self = Self {
        warm_ups: 3,
        startups: 20,
        memory_launches: 5,
        keystrokes: 2000,
        opens: 10,
        settle: Duration::from_secs(5),
        memory_pause: Duration::from_secs(1),
        limit: Duration::from_secs(30),
        measuring_limit: Duration::from_secs(30),
        // The application waits 90 s for it.
        server_limit: Duration::from_secs(120),
        attempts: 3,
        pause: Duration::from_millis(300),
        queries: &ALL_QUERIES,
        search_launches: 2,
        large_project_files: FILES,
        activations: 5,
        edits: 20,
    };

    /// Four times as long as the pause before a keystroke is.
    const LONG_KEYSTROKE: Duration = Duration::from_millis(200);

    /// The pause before an edit of a draft and a second more for its new version.
    const LONG_EDIT: Duration = Duration::from_millis(1200);

    /// A short run that checks that the measurement works. The first files of the large project have the
    /// file of its first query in the first package.
    pub const QUICK: Self = Self {
        warm_ups: 1,
        startups: 3,
        memory_launches: 1,
        keystrokes: 100,
        opens: 1,
        queries: &[QUERIES[0].0],
        search_launches: 1,
        large_project_files: 5_000,
        activations: 1,
        edits: 3,
        ..Self::TREND
    };
}

const LOOKS_AT_MEMORY: usize = 3;

/// What the run measures in: the project of stage 1 for the numbers of stage 1 and of the editor, so they
/// stay comparable with the rows before; the reference project and the large one for decision 2.
pub struct Places<'a> {
    /// The project of stage 1 with the files of the editor; no language server.
    pub fixture: Application<'a>,
    /// The reference project, trusted, without a language server.
    pub reference: Application<'a>,
    /// The same with the language server downloaded.
    pub with_server: Application<'a>,
    /// The project of 100 thousand files.
    pub large: Application<'a>,
    /// The repository of 50 thousand commits (`scripts/make-big-repository.py`), trusted, with the file of 5
    /// thousand lines; whoever runs the place changes [`REPOSITORY_CHURN`] in it again and again meanwhile.
    pub repository: Application<'a>,
    /// The project of stage 1, trusted: a program of the terminal runs there.
    pub trusted: Application<'a>,
    /// The project of stage 1 with the three examples of the SDK in the folder of plugins, what they ask for granted
    /// (stage 4, docs/decisions/0083).
    pub examples: Application<'a>,
    /// The same, the engine and the converter compiled again in each launch.
    pub examples_without_cache: Application<'a>,
    /// The project of stage 1 with [`plugins::SMALL`] small plugins.
    pub small_plugins: Application<'a>,
    /// The project of stage 1 with the plugin that loops at each edit.
    pub looping_plugin: Application<'a>,
    /// The project of [`source::LINES`] with the plugin of its language.
    pub grammar_plugin: Application<'a>,
}

/// The file of the repository that changes on the disk while the keys are typed: the status is read again.
pub const REPOSITORY_CHURN: &str = "src/core/long-history.ts";

#[derive(Clone, Debug, PartialEq)]
pub struct Numbers {
    /// The launch right after the build, if there are warm-ups. It is not a part of the trend.
    pub first: Option<Shown>,
    /// Milliseconds from the start of the process to the frame with the project.
    pub startup: Summary,
    /// Milliseconds to `main`.
    pub main: Summary,
    /// MiB.
    pub memory: Summary,
    pub without_graphics: Summary,
    pub peak: Summary,
    /// Milliseconds from the command that opens the large file to the frame with its text.
    pub open_text: Summary,
    /// The same to the frame with the colours of the syntax.
    pub open_highlighting: Summary,
    /// In the order of [`TYPING`].
    pub typing: Vec<Typing>,
    /// Size and scale of the window; more than one if they differ.
    pub window: String,
    /// Launches that were repeated because they were disturbed.
    pub repeated: usize,
    /// Milliseconds to the frame with the reference project.
    pub reference_startup: Summary,
    /// MiB with the reference project and its file of 5 thousand lines open, without a language server.
    pub project_memory: Summary,
    pub project_without_graphics: Summary,
    /// MiB with the reference project and a file of 100 thousand lines open, without a language server.
    pub large_file_memory: Summary,
    pub large_file_without_graphics: Summary,
    /// MiB of the language server with the reference project and its file of 5 thousand lines open.
    pub server_memory: Summary,
    /// Milliseconds from the frame with the text of that file to the first list of completions.
    pub server_answer: Summary,
    pub search: Searching,
    pub stage_3: Stage3,
    pub stage_4: Stage4,
}

/// The numbers of stage 4 (docs/decisions/0083): with third-party plugins.
#[derive(Clone, Debug, PartialEq)]
pub struct Stage4 {
    /// In the order of [`STAGE_4_TYPING`].
    pub typing: Vec<Typing>,
    /// Milliseconds to the frame with the project of stage 1, the three examples of the SDK in the folder of
    /// plugins; none of their code runs before something needs it (PL-3).
    pub startup: Summary,
    /// MiB with them.
    pub memory: Summary,
    pub without_graphics: Summary,
    /// What the application made of WASM in those launches, as it said: `engine`, `converter`.
    pub wasm: Vec<String>,
    /// Milliseconds from the command of Say Hello at the frame with the project to the end of its call: the engine
    /// and the converter compiled again, then from the cache of wasmtime.
    pub first_activation_without_cache: Summary,
    pub first_activation: Summary,
    /// Milliseconds of the activation of a small plugin once the engine is made: every one after the first of the
    /// launches that wake 10 and 50 of them.
    pub activation: Percentiles,
    /// Milliseconds from the write of the source of a draft to its new behaviour.
    pub reload: Percentiles,
    /// The memory with [`plugins::SMALL`] small plugins, none woken first, then [`plugins::WOKEN`] of them.
    pub woken: Vec<Woken>,
    /// The calls of the plugin that loops while the keys were typed, and how many of them its limit stopped.
    pub looping_calls: u64,
    pub looping_stopped: u64,
}

/// MiB of the application with small plugins, so many of them woken.
#[derive(Clone, Debug, PartialEq)]
pub struct Woken {
    pub count: usize,
    pub memory: Summary,
    pub without_graphics: Summary,
}

impl Stage4 {
    /// MiB without graphics that a woken plugin adds: the most woken against none.
    pub fn per_plugin(&self) -> Option<f64> {
        let (none, most) = (self.woken.first()?, self.woken.last()?);
        let more = most.without_graphics.median - none.without_graphics.median;
        #[expect(clippy::cast_precision_loss, reason = "a few plugins")]
        let count = (most.count - none.count) as f64;
        (count > 0.).then(|| more / count)
    }

    /// For a person: what the plugins cost.
    pub fn describe(&self) -> String {
        let mut text = String::from("third-party plugins (stage 4):\n");
        let _ = writeln!(
            text,
            "  the examples in the folder of plugins made of WASM: {}",
            if self.wasm.is_empty() {
                "nothing".to_owned()
            } else {
                self.wasm.join(", ")
            }
        );
        let Some(none) = self.woken.first() else {
            return text;
        };
        for woken in &self.woken[1..] {
            let more = woken.memory.median - none.memory.median;
            let without = woken.without_graphics.median - none.without_graphics.median;
            let _ = writeln!(
                text,
                "  {} woken of {}: {more:+.1} MiB, without graphics {without:+.1} MiB",
                woken.count,
                plugins::SMALL
            );
        }
        if let Some(each) = self.per_plugin() {
            let _ = writeln!(text, "  a woken plugin: {each:.2} MiB without graphics");
        }
        let _ = writeln!(
            text,
            "  the plugin that loops: {} calls while the keys were typed, {} stopped by its limit",
            self.looping_calls, self.looping_stopped
        );
        text
    }
}

/// The numbers of stage 3 (docs/decisions/0061): with the plugins of git and of the terminal at work.
#[derive(Clone, Debug, PartialEq)]
pub struct Stage3 {
    /// In the order of [`STAGE_3_TYPING`].
    pub typing: Vec<Typing>,
    /// Milliseconds to the frame with the repository of 50 thousand commits.
    pub startup: Summary,
    /// MiB with that repository, the file of 5 thousand lines, the window Git with the log and a terminal with
    /// the shell of the user; the shell is not counted.
    pub memory: Summary,
    pub without_graphics: Summary,
}

/// Milliseconds of keystrokes.
#[derive(Clone, Debug, PartialEq)]
pub struct Typing {
    pub scenario: TypingScenario,
    /// To the frame that is ready, without the wait for the display.
    pub latency: Percentiles,
    /// To the frame on the screen.
    pub shown: Percentiles,
    pub queued: Percentiles,
    pub handled: Percentiles,
    pub drawn: Percentiles,
    /// With the server: how many keystrokes had the list of completions in their frame.
    pub with_list: Option<usize>,
    /// With the server: seconds of the processor it took while the keys were typed.
    pub server_work: Option<f64>,
    /// What each third-party plugin cost while the keys were typed.
    pub plugins: Vec<PluginCost>,
}

impl Typing {
    fn of(scenario: TypingScenario, measured: &Measured) -> Option<Self> {
        let keystrokes = &measured.keystrokes;
        let of = |time: fn(&Keystroke) -> Duration| {
            Percentiles::of(keystrokes.iter().map(|keystroke| millis(time(keystroke))))
        };
        Some(Self {
            scenario,
            latency: of(Keystroke::latency)?,
            shown: of(|keystroke| keystroke.shown)?,
            queued: of(|keystroke| keystroke.queued)?,
            handled: of(|keystroke| keystroke.handled)?,
            drawn: of(|keystroke| keystroke.drawn)?,
            with_list: measured.with_list,
            server_work: measured.server_work.map(|work| work.as_secs_f64()),
            plugins: measured.plugins.clone(),
        })
    }

    /// For a person: where the time goes.
    pub fn describe(&self) -> String {
        let rows = [
            ("latency", self.latency),
            ("  queued", self.queued),
            ("  handled", self.handled),
            ("  drawn", self.drawn),
            ("to the screen", self.shown),
        ];
        let mut text = format!("typing, {}, ms\n", self.scenario.name);
        for (name, Percentiles { p50, p95, p99, max }) in rows {
            let _ = writeln!(
                text,
                "  {name:<14} p50 {p50:6.2}  p95 {p95:6.2}  p99 {p99:6.2}  max {max:6.2}"
            );
        }
        if let (Some(with_list), Some(work)) = (self.with_list, self.server_work) {
            let _ = writeln!(
                text,
                "  the list of completions was in the frame of {with_list} keystrokes; the language \
                 server took {work:.1} s of the processor meanwhile"
            );
        }
        text
    }
}

/// Search Everywhere on the project of 100 thousand files (`large_project`; NAV-6).
#[derive(Clone, Debug, PartialEq)]
pub struct Searching {
    /// Milliseconds from the frame with the project to the complete list of files; no target.
    pub list: Summary,
    /// Milliseconds from the last key of the query to the first frame with its files; the target is 100.
    pub first_results: Percentiles,
}

/// Where the time to the project went.
#[derive(Clone, Debug, PartialEq)]
pub struct Startup {
    /// The first warm-up.
    pub first: Option<Shown>,
    pub content: Summary,
    pub main: Summary,
}

/// MiB, the medians of the launches.
#[derive(Clone, Debug, PartialEq)]
pub struct Memories {
    pub total: Summary,
    pub without_graphics: Summary,
    pub peak: Summary,
    /// Of the language server, when it runs.
    pub server: Option<Summary>,
    /// Milliseconds to its first answer, when it runs.
    pub server_answer: Option<Summary>,
    /// Milliseconds of the activations of third-party plugins that the scenario woke, those of each launch.
    pub activations: Vec<Vec<f64>>,
}

/// Milliseconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Opening {
    pub text: Summary,
    pub highlighting: Summary,
}

fn millis(time: Duration) -> f64 {
    time.as_secs_f64() * 1e3
}

fn summary(numbers: Vec<f64>) -> Result<Summary, String> {
    Summary::of(numbers).ok_or_else(|| "nothing was measured".to_owned())
}

/// Runs all the launches. `say` is told what is going on; `before` is called before each kind of number
/// with its name, so the run can look at the machine.
pub fn measure(
    places: &Places,
    method: &Method,
    say: &mut dyn FnMut(&str),
    before: &mut dyn FnMut(&str),
) -> Result<Numbers, String> {
    let mut launcher = Launcher::new(method, say);

    before("the startup");
    let startup = launcher.startup(&places.fixture, "")?;
    before("the memory");
    let memory = launcher.memory(&places.fixture, None, "")?;
    before("the opening");
    let opening = launcher.opening(&places.fixture, source::LARGE.path)?;
    let mut typing = Vec::new();
    for scenario in TYPING.iter().filter(|scenario| !scenario.with_server) {
        before(&format!("typing, {}", scenario.name));
        typing.push(launcher.typing(&places.fixture, *scenario)?);
    }

    before("the startup on the reference project");
    let reference_startup = launcher.startup(&places.reference, " on the reference project")?;
    before("the memory with the reference project");
    let open = format!("open:{FILE_OF_5K_LINES}");
    let project = launcher.memory(
        &places.reference,
        Some(&open),
        " with the reference project",
    )?;
    before("the memory with a file of 100k lines");
    let open = format!("open:{}", reference::path_of(source::LARGE));
    let what = " with a file of 100k lines";
    let large_file = launcher.memory(&places.reference, Some(&open), what)?;
    before("the memory of the language server");
    let open = format!("server:open:{FILE_OF_5K_LINES}");
    let what = " with the language server";
    let with_server = launcher.memory(&places.with_server, Some(&open), what)?;
    for scenario in TYPING.iter().filter(|scenario| scenario.with_server) {
        before(&format!("typing, {}", scenario.name));
        typing.push(launcher.typing(&places.with_server, *scenario)?);
    }
    before("the search");
    let search = launcher.search(&places.large)?;

    let mut stage_3 = Vec::new();
    for scenario in STAGE_3_TYPING {
        before(&format!("typing, {}", scenario.name));
        let place = match scenario.around {
            Around::Repository => &places.repository,
            _ => &places.trusted,
        };
        stage_3.push(launcher.typing(place, scenario)?);
    }
    before("the startup in a repository of 50k commits");
    let where_ = " in a repository of 50k commits";
    let repository_startup = launcher.startup(&places.repository, where_)?;
    before("the memory with the plugins of stage 3");
    let open = format!("terminal:git:open:{}", source::MEDIUM.path);
    let what = " with the log of the repository and a terminal";
    let with_stage_3 = launcher.memory(&places.repository, Some(&open), what)?;
    let stage_4 = stage_4(&mut launcher, places, before)?;

    let no_server = || "the language server was not measured".to_owned();
    Ok(Numbers {
        first: startup.first,
        startup: startup.content,
        main: startup.main,
        memory: memory.total,
        without_graphics: memory.without_graphics,
        peak: memory.peak,
        open_text: opening.text,
        open_highlighting: opening.highlighting,
        typing,
        window: launcher.windows.join(" "),
        repeated: launcher.repeated,
        reference_startup: reference_startup.content,
        project_memory: project.total,
        project_without_graphics: project.without_graphics,
        large_file_memory: large_file.total,
        large_file_without_graphics: large_file.without_graphics,
        server_memory: with_server.server.ok_or_else(no_server)?,
        server_answer: with_server.server_answer.ok_or_else(no_server)?,
        search,
        stage_3: Stage3 {
            typing: stage_3,
            startup: repository_startup.content,
            memory: with_stage_3.total,
            without_graphics: with_stage_3.without_graphics,
        },
        stage_4,
    })
}

/// The numbers of the third-party plugins (docs/decisions/0083), after all the others.
fn stage_4(
    launcher: &mut Launcher,
    places: &Places,
    before: &mut dyn FnMut(&str),
) -> Result<Stage4, String> {
    // First the activations: each one waits for the engine and the converter, so the last one leaves them compiled in
    // the cache of the directory, and the startup and the memory are the ones of a user whose cache is there. A launch
    // that compiled them keeps tens of MiB more (docs/plans/stage-4/report-step-13.md).
    before("the first activation, the engine compiled again");
    let what = ", the engine and the converter compiled again";
    let first_activation_without_cache =
        launcher.activation(&places.examples_without_cache, what)?;
    before("the first activation");
    let first_activation = launcher.activation(&places.examples, ", from the cache")?;
    let with_examples = " with the three examples in the folder of plugins";
    before("the startup with the examples of plugins");
    launcher.wasm.clear();
    let startup = launcher.startup(&places.examples, with_examples)?;
    before("the memory with the examples of plugins");
    let memory = launcher.memory(&places.examples, None, with_examples)?;
    let wasm = std::mem::take(&mut launcher.wasm);

    // The same for the small plugins: the launch of the reload is the first one with them.
    before("the reload of a draft");
    let reload = launcher.reload(&places.small_plugins)?;
    let mut woken = Vec::new();
    let mut activations = Vec::new();
    for count in [0].into_iter().chain(plugins::WOKEN) {
        before(&format!("the memory with {count} plugins woken"));
        let scenario =
            (count > 0).then(|| plugins::registered(plugins::SMALL, &plugins::wake(count)));
        let what = format!(
            " with {} small plugins, {count} of them woken",
            plugins::SMALL
        );
        let memories = launcher.memory(&places.small_plugins, scenario.as_deref(), &what)?;
        if memories
            .activations
            .iter()
            .any(|launch| launch.len() != count)
        {
            return Err(format!("the application did not wake {count} plugins"));
        }
        // The first one of a launch may wait for the engine.
        let after_the_first = memories
            .activations
            .iter()
            .flat_map(|launch| launch.iter().skip(1));
        activations.extend(after_the_first);
        woken.push(Woken {
            count,
            memory: memories.total,
            without_graphics: memories.without_graphics,
        });
    }
    let activation =
        Percentiles::of(activations).ok_or("no plugin was woken once the engine was made")?;

    let mut typing = Vec::new();
    for scenario in STAGE_4_TYPING {
        before(&format!("typing, {}", scenario.name));
        let place = match scenario.around {
            Around::LoopingPlugin => &places.looping_plugin,
            Around::GrammarPlugin => &places.grammar_plugin,
            _ => &places.fixture,
        };
        typing.push(launcher.typing(place, scenario)?);
    }
    let looping = typing[0]
        .plugins
        .iter()
        .find(|cost| cost.id == plugins::LOOPING);
    let looping = looping.ok_or("the plugin that loops was not there while the keys were typed")?;
    if looping.errors == 0 {
        return Err(format!(
            "the plugin that loops was not stopped by its limit while the keys were typed: {looping:?}"
        ));
    }
    Ok(Stage4 {
        startup: startup.content,
        memory: memory.total,
        without_graphics: memory.without_graphics,
        wasm,
        first_activation_without_cache,
        first_activation,
        activation,
        reload,
        woken,
        looping_calls: looping.calls,
        looping_stopped: looping.errors,
        typing,
    })
}

/// The memory a look found.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Looked {
    application: Memory,
    /// Bytes of the processes the application started.
    server: Option<u64>,
}

/// What may run next to the application while its memory is looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    Nothing,
    /// A language server, whose memory is looked at too.
    Server,
    /// The shell of a terminal and what it runs: not counted.
    Shell,
}

/// `None` if the window went out of sight. With [`Next::Server`], a language server must run next to the
/// application; with [`Next::Nothing`] nothing may.
fn memory_of(running: &mut Running, method: &Method, next: Next) -> Result<Option<Looked>, String> {
    thread::sleep(method.settle);
    let mut looks = Vec::new();
    for look in 0..LOOKS_AT_MEMORY {
        if look > 0 {
            thread::sleep(method.memory_pause);
        }
        let memory = Memory::of(running.id());
        let children = running.children()?;
        let of_server = match (next, children.as_slice()) {
            (Next::Nothing | Next::Shell, []) | (Next::Shell, _) => None,
            (Next::Nothing, children) => {
                return Err(format!(
                    "the application runs a program next to it ({children:?}): its memory would be \
                     the one with a language server"
                ));
            }
            (Next::Server, []) => {
                return Err("the application runs no language server next to it".into());
            }
            (Next::Server, children) => {
                let sizes = children.iter().map(|child| Memory::of(*child));
                Some(
                    sizes
                        .map(|size| size.map(|size| size.total))
                        .sum::<Result<u64, _>>()?,
                )
            }
        };
        // Looked at before the answer: a process that is gone has no memory.
        if !running.was_in_sight()? {
            return Ok(None);
        }
        looks.push(Looked {
            application: memory?,
            server: of_server,
        });
    }
    Ok(Some(middle(looks)))
}

/// The look whose total is the median, the one of the server when it runs: its other numbers were taken
/// at the same moment.
fn middle(mut looks: Vec<Looked>) -> Looked {
    looks.sort_by_key(|look| look.server.unwrap_or(look.application.total));
    looks[looks.len() / 2]
}

#[expect(clippy::cast_precision_loss, reason = "sizes are far below 2^52")]
fn mebibytes(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1 << 20)
}

/// Launches the application again and again and keeps count of what was disturbed.
pub struct Launcher<'a> {
    method: &'a Method,
    say: &'a mut dyn FnMut(&str),
    pub repeated: usize,
    pub windows: Vec<String>,
    /// What the launches that counted made of WASM, as they said (`startup wasm …`).
    pub wasm: Vec<String>,
}

impl<'a> Launcher<'a> {
    pub fn new(method: &'a Method, say: &'a mut dyn FnMut(&str)) -> Self {
        Self {
            method,
            say,
            repeated: 0,
            windows: Vec::new(),
            wasm: Vec::new(),
        }
    }

    /// The warm-ups, then the startups. `where_` ends what is said.
    pub fn startup(&mut self, application: &Application, where_: &str) -> Result<Startup, String> {
        let method = self.method;
        (self.say)(&format!("{} warm-up launches{where_}", method.warm_ups));
        let warm_ups = self.run(application, method.warm_ups, |_, shown| Ok(Some(shown)))?;
        (self.say)(&format!(
            "{} launches for the startup{where_}",
            method.startups
        ));
        let startups = self.run(application, method.startups, |_, shown| Ok(Some(shown)))?;
        let of_startups = |time: fn(&Shown) -> Duration| {
            summary(startups.iter().map(|shown| millis(time(shown))).collect())
        };
        Ok(Startup {
            first: warm_ups.into_iter().next(),
            content: of_startups(|shown| shown.content)?,
            main: of_startups(|shown| shown.main)?,
        })
    }

    /// The memory once the project is shown, or once the application did `scenario`. With `server:` in
    /// it, the one of the language server too.
    pub fn memory(
        &mut self,
        application: &Application,
        scenario: Option<&str>,
        what: &str,
    ) -> Result<Memories, String> {
        let method = self.method;
        let launches = method.memory_launches;
        (self.say)(&format!("{launches} launches for the memory{what}"));
        let next = match scenario {
            Some(scenario) if scenario.starts_with("server:") => Next::Server,
            Some(scenario) if scenario.starts_with("terminal:") => Next::Shell,
            _ => Next::Nothing,
        };
        let looked = match scenario {
            None => self.run(application, launches, |running, _| {
                let looked = memory_of(running, method, next)?;
                Ok(looked.map(|looked| (looked, Measured::default())))
            })?,
            Some(scenario) => {
                let limit = self.limit_of(scenario);
                self.run_scenario(
                    application,
                    launches,
                    Some(scenario),
                    OUT_OF_FOCUS,
                    |running, _| {
                        let Some(measured) = running.wait_for_findings(limit)? else {
                            return Ok(None);
                        };
                        let looked = memory_of(running, method, next)?;
                        Ok(looked.map(|looked| (looked, measured)))
                    },
                )?
            }
        };
        let of = |bytes: fn(&Memory) -> u64| {
            let sizes = looked
                .iter()
                .map(|(looked, _)| mebibytes(bytes(&looked.application)));
            summary(sizes.collect())
        };
        let servers: Option<Vec<f64>> = looked
            .iter()
            .map(|(looked, _)| looked.server.map(mebibytes))
            .collect();
        let answers: Option<Vec<f64>> = looked
            .iter()
            .map(|(_, measured)| measured.server.map(millis))
            .collect();
        let activations = looked.iter().map(|(_, measured)| {
            let activations = measured.activations.iter();
            activations.map(|time| millis(*time)).collect()
        });
        Ok(Memories {
            total: of(|memory| memory.total)?,
            without_graphics: of(|memory| memory.without_graphics)?,
            peak: of(|memory| memory.peak)?,
            server: servers.map(summary).transpose()?,
            server_answer: answers.map(summary).transpose()?,
            activations: activations.collect(),
        })
    }

    /// From the command of the first example at the frame with the project to the end of its call, in launches of
    /// their own: the activation of the first plugin of a process, which waits for the engine and the converter
    /// made in the background since the first frame.
    pub fn activation(&mut self, application: &Application, what: &str) -> Result<Summary, String> {
        let method = self.method;
        let launches = method.activations;
        (self.say)(&format!(
            "{launches} launches for the first activation{what}"
        ));
        let wake = format!("wake:{}", plugins::FIRST_COMMAND);
        let scenario = plugins::registered(plugins::EXAMPLES.len(), &wake);
        let limit = self.limit_of(&scenario);
        let measured = self.measure_itself(application, launches, &scenario, limit)?;
        let times = measured
            .iter()
            .map(|measured| match measured.activations[..] {
                [activation] => Ok(millis(activation)),
                _ => Err("the application did not measure the activation of the plugin"),
            });
        summary(times.collect::<Result<_, _>>()?)
    }

    /// From each write of the version of the first small plugin to the first call of its command that shows it.
    pub fn reload(&mut self, application: &Application) -> Result<Percentiles, String> {
        let edits = self.method.edits;
        (self.say)(&format!("{edits} edits of the source of a draft"));
        let reload = format!("reload:{edits}:{}", plugins::version(1));
        let scenario = plugins::registered(plugins::SMALL, &reload);
        let limit =
            self.limit_of(&scenario) + Method::LONG_EDIT * u32::try_from(edits).unwrap_or(u32::MAX);
        let measured = self.measure_itself(application, 1, &scenario, limit)?;
        let reloads = measured.first().map(|measured| &measured.reloads);
        let reloads = reloads.filter(|reloads| reloads.len() == edits);
        let reloads = reloads.ok_or("the application did not measure every edit")?;
        let reloaded = Percentiles::of(reloads.iter().map(|time| millis(*time)));
        let reloaded = reloaded.ok_or("the application did not measure every edit")?;
        (self.say)(&format!(
            "  p50 {:.1} ms, p95 {:.1} ms, worst {:.1} ms",
            reloaded.p50, reloaded.p95, reloaded.max
        ));
        Ok(reloaded)
    }

    /// From the command that opens `path` to its text and to its colours.
    pub fn opening(&mut self, application: &Application, path: &str) -> Result<Opening, String> {
        let method = self.method;
        (self.say)(&format!("{} launches that open a file", method.opens));
        let open = format!("open:{path}");
        let opens =
            self.measure_itself(application, method.opens, &open, method.measuring_limit)?;
        let of_opens = |time: fn(&Measured) -> Option<Duration>| {
            let times = opens.iter().map(|measured| time(measured).map(millis));
            let times = times.collect::<Option<_>>();
            summary(times.ok_or("the application did not measure how a file opens")?)
        };
        Ok(Opening {
            text: of_opens(|measured| measured.text)?,
            highlighting: of_opens(|measured| measured.highlighting)?,
        })
    }

    pub fn typing(
        &mut self,
        application: &Application,
        scenario: TypingScenario,
    ) -> Result<Typing, String> {
        let method = self.method;
        (self.say)(&format!(
            "{} keystrokes, {}",
            method.keystrokes, scenario.name
        ));
        let typed = scenario.scenario(method.keystrokes);
        let limit = self.limit_of(&typed)
            + Method::LONG_KEYSTROKE * u32::try_from(method.keystrokes).unwrap_or(u32::MAX);
        let measured = self.measure_itself(application, 1, &typed, limit)?;
        let typed = measured.first().and_then(|measured| {
            let is_whole = measured.keystrokes.len() == method.keystrokes;
            let is_whole = is_whole && (measured.server_work.is_some() == scenario.with_server);
            Typing::of(scenario, measured).filter(|_| is_whole)
        });
        let typed = typed.ok_or("the application did not measure every keystroke")?;
        (self.say)(&typed.describe());
        Ok(typed)
    }

    /// Each query in launches of their own: each launch builds the list once and searches
    /// `search::SEARCHES` times (in the application).
    pub fn search(&mut self, application: &Application) -> Result<Searching, String> {
        let method = self.method;
        // The list of a large project is built while the window opens; a cold disk takes longer.
        let limit = method.measuring_limit * 2;
        let (mut lists, mut searches) = (Vec::new(), Vec::new());
        for query in method.queries {
            let launches = method.search_launches;
            (self.say)(&format!("{launches} launches that search for `{query}`"));
            let scenario = format!("search:{query}");
            let measured = self.measure_itself(application, launches, &scenario, limit)?;
            for measured in measured {
                lists.push(
                    measured
                        .list
                        .ok_or("the application did not say when the list was built")?,
                );
                searches.extend(measured.searches);
            }
        }
        let first_results = Percentiles::of(searches.into_iter().map(millis));
        Ok(Searching {
            list: summary(lists.into_iter().map(millis).collect())?,
            first_results: first_results.ok_or("the application did not search")?,
        })
    }

    /// How long a launch that measures itself may take, besides its keystrokes.
    fn limit_of(&self, scenario: &str) -> Duration {
        let limit = self.method.measuring_limit;
        if scenario.starts_with("server:") {
            limit + self.method.server_limit
        } else {
            limit
        }
    }

    /// Launches the application `count` times. `look` is called while it shows the project; without an
    /// answer the launch is repeated.
    fn run<T>(
        &mut self,
        application: &Application,
        count: usize,
        look: impl FnMut(&mut Running, Shown) -> Result<Option<T>, String>,
    ) -> Result<Vec<T>, String> {
        self.run_scenario(application, count, None, OUT_OF_SIGHT, look)
    }

    /// The same with the application measuring itself.
    fn measure_itself(
        &mut self,
        application: &Application,
        count: usize,
        scenario: &str,
        limit: Duration,
    ) -> Result<Vec<Measured>, String> {
        self.run_scenario(
            application,
            count,
            Some(scenario),
            OUT_OF_FOCUS,
            |running, _| running.wait_for_findings(limit),
        )
    }

    /// `no_answer` is why `look` has no answer.
    fn run_scenario<T>(
        &mut self,
        application: &Application,
        count: usize,
        scenario: Option<&str>,
        no_answer: &'static str,
        mut look: impl FnMut(&mut Running, Shown) -> Result<Option<T>, String>,
    ) -> Result<Vec<T>, String> {
        let mut answers = Vec::new();
        let mut attempt = 1;
        while answers.len() < count {
            let mut running = application.start(scenario)?;
            let outcome = running.wait_for_content(self.method.limit)?;
            let disturbed = match outcome {
                Outcome::Disturbed(why) => why,
                Outcome::Shown(shown) => {
                    let window = shown.window.clone();
                    match look(&mut running, shown)? {
                        None => no_answer,
                        Some(answer) => {
                            if !self.windows.contains(&window) {
                                self.windows.push(window);
                            }
                            answers.push(answer);
                            attempt = 1;
                            for part in self.end(running)? {
                                if !self.wasm.contains(&part) {
                                    self.wasm.push(part);
                                }
                            }
                            continue;
                        }
                    }
                }
            };
            self.end(running)?;
            let disturbed = format!("{disturbed}{}", in_front());
            if attempt == self.method.attempts {
                return Err(format!(
                    "{attempt} launches one after another were disturbed: {disturbed}. Leave the screen \
                     and the keyboard alone while the benchmark runs"
                ));
            }
            (self.say)(&format!("the launch is repeated: {disturbed}"));
            attempt += 1;
            self.repeated += 1;
        }
        Ok(answers)
    }

    /// Ends the launch after a pause; what it made of WASM by then, which must be nothing without third-party
    /// plugins.
    fn end(&self, mut running: Running) -> Result<Vec<String>, String> {
        thread::sleep(self.method.pause);
        let wasm = running.wasm();
        drop(running);
        thread::sleep(self.method.pause);
        wasm
    }
}

/// ` (in front: Slack)`: who took the screen, for the person who reads why a launch was repeated. Empty
/// when the system does not say.
fn in_front() -> String {
    let script = "ObjC.import('AppKit'); $.NSWorkspace.sharedWorkspace.frontmostApplication.localizedName.js";
    let output = std::process::Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e", script])
        .output();
    let name = output.map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
    match name {
        Ok(name) if !name.is_empty() => format!(" (in front: {name})"),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(total: u64, server: Option<u64>) -> Looked {
        Looked {
            application: Memory {
                total,
                without_graphics: total - 1,
                peak: total + 1,
            },
            server,
        }
    }

    #[test]
    fn qa1_the_look_in_the_middle_is_taken_as_a_whole() {
        assert_eq!(
            middle(vec![look(30, None), look(10, None), look(20, None)]),
            look(20, None)
        );
        // With a server, by its memory: that is the number of the look.
        let looks = vec![look(30, Some(5)), look(10, Some(9)), look(20, Some(1))];
        assert_eq!(middle(looks), look(30, Some(5)));
    }

    /// As on stage 0: the numbers are compared with the ones of docs/decisions/0003.
    #[test]
    fn qa1_sizes_are_in_mebibytes() {
        assert!((mebibytes(3 << 19) - 1.5).abs() < 1e-9);
    }

    /// The scenarios with the server type in the reference project, the others in the one of stage 1.
    #[test]
    fn qa1_every_file_is_typed_in_with_the_server_and_without_it() {
        for file in source::FILES {
            let with: Vec<_> = TYPING.iter().filter(|it| it.file == file).collect();
            assert_eq!(with.len(), 2, "{}", file.path);
            assert_ne!(with[0].with_server, with[1].with_server);
        }
        assert_eq!(TYPING[1].scenario(5), "typing:5:package-00/medium.ts");
        assert_eq!(
            TYPING[4].scenario(5),
            "server:typing:5:webcyclone-benchmark/medium.ts"
        );
        let names: std::collections::BTreeSet<_> = TYPING.iter().map(|it| it.name).collect();
        assert_eq!(names.len(), TYPING.len());
    }

    /// QA-1, stage 3 (docs/decisions/0061): what the application is asked to do around the typing.
    #[test]
    fn qa1_the_scenarios_of_stage_3_say_what_goes_on_around_the_editor() {
        let scenarios: Vec<String> = STAGE_3_TYPING.iter().map(|it| it.scenario(5)).collect();
        assert_eq!(
            scenarios,
            [
                "git:typing:5:package-00/medium.ts",
                "stream:yes:typing:5:package-00/medium.ts",
                "stream:cat:../stream.txt:typing:5:package-00/medium.ts",
            ]
        );
        assert!(TYPING.iter().all(|it| it.around == Around::Nothing));
    }

    /// QA-1, stage 4 (docs/decisions/0083): the plugin is registered before the file is opened; next to the typing
    /// with the plugin that loops is the same typing without it.
    #[test]
    fn qa1_the_scenarios_of_stage_4_wait_for_their_plugins() {
        let scenarios: Vec<String> = STAGE_4_TYPING.iter().map(|it| it.scenario(5)).collect();
        assert_eq!(
            scenarios,
            [
                "plugins:1:typing:5:package-00/medium.ts",
                "typing:5:package-00/medium.ts",
                "plugins:1:typing:5:lines.jsonl",
            ]
        );
        assert_eq!(STAGE_4_TYPING[0].file, STAGE_4_TYPING[1].file);
        assert_eq!(STAGE_4_TYPING[1].scenario(5), TYPING[1].scenario(5));
    }

    /// The memory a woken plugin adds is the one without the surfaces of the window, which the system decides.
    #[test]
    fn pl17_a_woken_plugin_costs_the_memory_it_adds_to_none_woken() {
        let woken = |count, total: f64, without: f64| Woken {
            count,
            memory: Summary {
                median: total,
                min: total,
                max: total,
            },
            without_graphics: Summary {
                median: without,
                min: without,
                max: without,
            },
        };
        let stage = |woken: Vec<Woken>| Stage4 {
            typing: Vec::new(),
            startup: Summary {
                median: 1.,
                min: 1.,
                max: 1.,
            },
            memory: Summary {
                median: 1.,
                min: 1.,
                max: 1.,
            },
            without_graphics: Summary {
                median: 1.,
                min: 1.,
                max: 1.,
            },
            wasm: vec!["engine".into(), "converter".into()],
            first_activation_without_cache: Summary {
                median: 1.,
                min: 1.,
                max: 1.,
            },
            first_activation: Summary {
                median: 1.,
                min: 1.,
                max: 1.,
            },
            activation: Percentiles {
                p50: 1.,
                p95: 1.,
                p99: 1.,
                max: 1.,
            },
            reload: Percentiles {
                p50: 1.,
                p95: 1.,
                p99: 1.,
                max: 1.,
            },
            woken,
            looping_calls: 10,
            looping_stopped: 9,
        };
        let stage_4 = stage(vec![
            woken(0, 120., 40.),
            woken(1, 140., 40.5),
            woken(50, 100., 65.),
        ]);
        assert_eq!(stage_4.per_plugin(), Some(0.5));
        let text = stage_4.describe();
        assert!(
            text.contains("1 woken of 50: +20.0 MiB, without graphics +0.5 MiB"),
            "{text}"
        );
        assert!(
            text.contains("50 woken of 50: -20.0 MiB, without graphics +25.0 MiB"),
            "{text}"
        );
        assert!(
            text.contains("a woken plugin: 0.50 MiB without graphics"),
            "{text}"
        );
        assert!(text.contains("made of WASM: engine, converter"), "{text}");
        assert!(
            text.contains("10 calls while the keys were typed, 9 stopped by its limit"),
            "{text}"
        );
        assert_eq!(stage(vec![woken(0, 1., 1.)]).per_plugin(), None);
    }
}
