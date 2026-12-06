//! A scenario of `webcyclone --benchmark` in the window of a process that does not take the focus (docs/decisions/0083):
//! the numbers of stage 4 that can be taken while a person works at the machine. The window is opened as the tests
//! open it (`webcyclone_app::start`, the application is not activated), its frames are drawn on purpose right after
//! what is measured (`webcyclone_app::benchmark_without_focus`): `drawn` is the work of that frame, there is no display
//! to wait for. The files are the ones of the benchmark, written by `webcyclone-app-benchmark --fixture`. Pass
//! `-NSAppSleepDisabled YES` after the arguments, else the system puts the inactive process to sleep (App Nap).
//!
//!   cargo run --release -p webcyclone-app-benchmark -- --fixture <directory> .
//!   cargo build --release -p webcyclone-app --example benchmark_without_focus
//!   target/release/examples/benchmark_without_focus <config> <project> <scenario> [--memory] -NSAppSleepDisabled YES
//!
//! It prints the lines `--benchmark` prints (`startup wasm …` and `benchmark …`), then what they say: the keystrokes
//! (p50, p95, p99 and the longest, of the latency and of its parts), the activations, the edits. With `--memory` it
//! waits 5 s after the scenario and looks at its memory three times, 1 s apart, as `footprint` of the system says
//! (`phys_footprint`, MiB); their median is the number. With `--record <plugin>` the calls of that third-party plugin
//! are recorded while the scenario runs (AG-9, docs/decisions/0095): the recording starts once the plugin is
//! registered, before the scenario, and its size is printed at the end.

use std::{process::Command, time::Duration};

use gpui_kit::{App, AppContext as _};
use webcyclone_app::{Measurement, Milestone, Scenario, Startup, benchmark_without_focus, start};
use webcyclone_core::Paths;

/// From the end of the scenario to the first look at the memory, and between two looks: as the benchmark waits.
const SETTLE: Duration = Duration::from_secs(5);
const BETWEEN_LOOKS: Duration = Duration::from_secs(1);

fn main() {
    // `-NSAppSleepDisabled YES` is for the system: neither the option nor its value is ours.
    let mut args = Vec::new();
    let mut given = std::env::args().skip(1);
    while let Some(arg) = given.next() {
        if arg.starts_with("-NS") {
            given.next();
            continue;
        }
        args.push(arg);
    }
    let usage = "usage: benchmark_without_focus <config> <project> <scenario> [--memory] [--record <plugin>] \
                 -NSAppSleepDisabled YES";
    let with_memory = args.iter().any(|arg| arg == "--memory");
    args.retain(|arg| arg != "--memory");
    let record = args.iter().position(|arg| arg == "--record").map(|at| {
        let plugin = args
            .get(at + 1)
            .cloned()
            .unwrap_or_else(|| panic!("{usage}"));
        args.drain(at..at + 2);
        plugin
    });
    let [config, project, scenario] = args.as_slice() else {
        panic!("{usage}");
    };
    let scenario: Scenario = scenario.parse().unwrap_or_else(|()| panic!("{usage}"));
    let (config, project) = (
        std::path::PathBuf::from(config),
        std::path::PathBuf::from(project),
    );
    webcyclone_app::gpui_application().run(move |cx| {
        let startup = Startup {
            paths: Ok(Paths::new(&config)),
            ..Startup::new(project.clone())
        };
        let app = start(startup, App::quit, cx).expect("the project opens");
        webcyclone_app::report_startup(
            &app,
            |milestone| {
                if matches!(milestone, Milestone::Wasm(_)) {
                    milestone.print();
                }
            },
            cx,
        );
        let (said, measurements) = async_channel::unbounded();
        let plugins = app.plugins.clone();
        cx.spawn(async move |cx| {
            if let Some(id) = &record {
                // The plugin is registered in the background; its recording starts before the scenario.
                let registered = |plugins: &webcyclone_plugin_host::lifecycle::ProjectPlugins| {
                    plugins.statuses().iter().any(|status| {
                        status.id == *id
                            && matches!(
                                status.state,
                                webcyclone_plugin_host::lifecycle::PluginState::Registered
                                    | webcyclone_plugin_host::lifecycle::PluginState::Running
                            )
                    })
                };
                while !registered(&plugins) {
                    cx.background_executor()
                        .timer(Duration::from_millis(20))
                        .await;
                }
                let name = plugins.start_recording(id, Some("typing".into())).await;
                println!("recording {id}: {name:?}");
            }
            cx.update(|cx| {
                benchmark_without_focus(
                    &app,
                    scenario,
                    move |measurement| {
                        let _ = said.try_send(measurement);
                    },
                    cx,
                )
            });
            let mut all = Vec::new();
            while let Ok(measurement) = measurements.recv().await {
                println!("{measurement}");
                let is_last = matches!(
                    measurement,
                    Measurement::Done | Measurement::Disturbed | Measurement::Failed(_)
                );
                all.push(measurement);
                if is_last {
                    break;
                }
            }
            print!("{}", summary(&all));
            if let Some(id) = &record {
                match plugins.stop_recording(id).await {
                    Ok(kept) => println!(
                        "recording kept: {} calls into the plugin, {} bytes, {}",
                        kept.calls,
                        kept.bytes,
                        kept.file.display()
                    ),
                    Err(error) => println!("recording: {error}"),
                }
            }
            if with_memory {
                let looks = cx
                    .background_spawn(async {
                        std::thread::sleep(SETTLE);
                        (0..3)
                            .map(|look| {
                                if look > 0 {
                                    std::thread::sleep(BETWEEN_LOOKS);
                                }
                                footprint()
                            })
                            .collect::<Vec<_>>()
                    })
                    .await;
                let mut sizes: Vec<f64> = looks.into_iter().flatten().collect();
                sizes.sort_by(f64::total_cmp);
                match sizes.get(sizes.len() / 2) {
                    Some(median) => println!("memory {median:.1} MiB (looks {sizes:.1?})"),
                    None => println!("memory: footprint did not say"),
                }
            }
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// `phys_footprint` of this process in MiB, as `footprint` of the system says.
fn footprint() -> Option<f64> {
    let process = std::process::id().to_string();
    let output = Command::new("/usr/bin/footprint")
        .args(["-f", "bytes", "-p", &process])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("phys_footprint:"))?;
    let bytes: f64 = line.trim().strip_suffix(" B")?.parse().ok()?;
    Some(bytes / f64::from(1 << 20))
}

/// p50, p95, p99 and the longest, as the benchmark takes them: each one of the numbers.
fn percentiles(mut numbers: Vec<f64>) -> String {
    if numbers.is_empty() {
        return "none".to_owned();
    }
    numbers.sort_by(f64::total_cmp);
    let at = |percent: usize| numbers[(numbers.len() * percent).div_ceil(100) - 1];
    format!(
        "p50 {:.2}  p95 {:.2}  p99 {:.2}  max {:.2} ms of {}",
        at(50),
        at(95),
        at(99),
        numbers[numbers.len() - 1],
        numbers.len()
    )
}

fn summary(all: &[Measurement]) -> String {
    let millis = |time: Duration| time.as_secs_f64() * 1e3;
    let keystrokes: Vec<_> = all
        .iter()
        .filter_map(|it| match it {
            Measurement::Keystroke(times) => Some(*times),
            _ => None,
        })
        .collect();
    let mut text = String::new();
    if !keystrokes.is_empty() {
        let of = |part: fn(&webcyclone_app::KeystrokeTimes) -> Duration| {
            percentiles(keystrokes.iter().map(|times| millis(part(times))).collect())
        };
        text.push_str(&format!(
            "keystroke to its frame: {}\n  queued   {}\n  handled  {}\n  drawn    {}\n",
            of(|times| times.queued + times.handled + times.drawn),
            of(|times| times.queued),
            of(|times| times.handled),
            of(|times| times.drawn),
        ));
    }
    let times = |pick: fn(&Measurement) -> Option<Duration>| -> Vec<f64> {
        all.iter().filter_map(pick).map(millis).collect()
    };
    let activations = times(|it| match it {
        Measurement::Activation(time) => Some(*time),
        _ => None,
    });
    if let Some((first, rest)) = activations.split_first() {
        text.push_str(&format!("first activation: {first:.2} ms\n"));
        if !rest.is_empty() {
            text.push_str(&format!(
                "activations after it: {}\n",
                percentiles(rest.to_vec())
            ));
        }
    }
    let reloads = times(|it| match it {
        Measurement::Reload(time) => Some(*time),
        _ => None,
    });
    if !reloads.is_empty() {
        text.push_str(&format!(
            "edit to new behaviour: {}\n",
            percentiles(reloads)
        ));
    }
    text
}
